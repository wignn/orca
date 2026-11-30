/** Provider-independent tool loop. No UI state or market globals, so behavior is testable. */
export interface AgentTool {
  name: string
  description: string
  inputSchema: {
    type: 'object'
    properties: Record<string, { type: string; description?: string; enum?: string[] }>
    required?: string[]
  }
}

export interface AgentCall {
  id: string
  name: string
  args: Record<string, any>
  result?: any
  isError?: boolean
  isRunning?: boolean
  durationMs?: number
}

export type AgentWireMessage = Record<string, any> & { role: string }
export type AgentProtocol = 'chat' | 'responses'

export function assertToolPermission(name: string, prompt: string): void {
  if (name.startsWith('draw_')) {
    if (/\b(jangan|tanpa|do not|don't|without)\s+(?:di\s*)?(?:gambar|draw|plot|garis|overlay)/i.test(prompt) ||
      !/\b(gambar(?:kan)?|gambarin|draw|plot|tandai|tandain|pasang(?:kan)?\s+garis|tambahkan\s+(?:garis|level)|overlay)\b/i.test(prompt)) {
      throw new Error('Chart drawings need an explicit request in the current message')
    }
  }
  if (name === 'clear_chart_drawings' &&
    (!/\b(clear|remove|hapus|bersihkan)\b/i.test(prompt) || !/\b(drawings?|garis|gambar|level|zones?|trendline|overlay)\b/i.test(prompt) ||
    /\b(jangan|do not|don't)\s+(?:hapus|clear|remove)/i.test(prompt))) throw new Error('Clearing AI drawings needs an explicit request')
  if (name === 'run_piascript_backtest' && (!/\b(backtest|uji\s+(?:strategi|balik)|tes\s+strategi)\b/i.test(prompt) || /\b(jangan|tanpa|do not|don't|without)\s+(?:run\s+)?backtest/i.test(prompt))) {
    throw new Error('Backtests need an explicit request; do not substitute a strategy for an analysis question')
  }
}

export function remoteHttpOrigin(baseUrl: string): string | null {
  try {
    const url = new URL(baseUrl.trim())
    return url.protocol === 'http:' && !['localhost', '127.0.0.1', '[::1]'].includes(url.hostname) ? url.origin : null
  } catch { return null }
}

export function providerEndpoint(baseUrl: string, protocol: AgentProtocol = 'chat', insecureHttpOrigin?: string): string {
  const url = new URL(baseUrl.trim())
  const local = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname)
  if (url.username || url.password || url.search || url.hash) throw new Error('Endpoint must not contain credentials, query parameters, or fragments')
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && (local || insecureHttpOrigin === url.origin))) {
    throw new Error('Use HTTPS, or explicitly allow unencrypted HTTP for this provider in Settings')
  }
  url.pathname = url.pathname.replace(/\/(chat\/completions|responses)\/?$/, '').replace(/\/+$/, '')
  return `${url.toString().replace(/\/+$/, '')}/${protocol === 'responses' ? 'responses' : 'chat/completions'}`
}

export function validateToolArguments(definition: AgentTool, raw: unknown): Record<string, any> {
  const args = typeof raw === 'string' ? JSON.parse(raw || '{}') : raw
  if (!args || typeof args !== 'object' || Array.isArray(args)) throw new Error('Arguments must be a JSON object')
  const normalized: Record<string, any> = {}
  for (const [key, value] of Object.entries(args)) {
    const field = definition.inputSchema.properties[key]
    if (!field) throw new Error(`Unknown argument: ${key}`)
    if (value === null) continue // Nullable optional fields from strict-compatible providers.
    if (typeof value !== field.type || (typeof value === 'number' && !Number.isFinite(value))) {
      throw new Error(`${key} must be ${field.type}`)
    }
    if (field.enum && !field.enum.includes(String(value))) throw new Error(`${key} must be one of ${field.enum.join(', ')}`)
    if (typeof value === 'string' && value.length > (key === 'script' ? 8000 : 500)) throw new Error(`${key} is too long`)
    normalized[key] = typeof value === 'string' && key !== 'script' ? value.trim() : value
  }
  for (const key of definition.inputSchema.required || []) {
    if (normalized[key] === undefined || normalized[key] === '') throw new Error(`Missing required argument: ${key}`)
  }
  return normalized
}

export function visibleAgentContent(raw: unknown): string {
  const text = typeof raw === 'string' ? raw : Array.isArray(raw)
    ? raw.filter((item) => item?.type === 'text' || item?.type === 'output_text').map((item) => item.text || '').join('\n')
    : ''
  return text.replace(/<(thought|thinking|think)>[\s\S]*?<\/\1>/gi, '')
    .replace(/<(?:thought|thinking|think)>[\s\S]*$/gi, '').trim()
}

export function parseProviderBody(raw: string): any {
  const text = raw.trim()
  try { return JSON.parse(text) } catch {}
  if (!text.includes('data:')) throw new Error('Provider returned invalid JSON; check the API endpoint')
  let content = ''
  let reasoning = ''
  let finishReason = 'stop'
  const calls: any[] = []
  for (const line of text.split('\n')) {
    if (!line.trim().startsWith('data:')) continue
    const data = line.trim().slice(5).trim()
    if (!data || data === '[DONE]') continue
    let event: any
    try { event = JSON.parse(data) } catch { continue }
    if (event.error) throw new Error(event.error.message || 'Provider stream failed')
    const choice = event.choices?.[0]
    const delta = choice?.delta || choice?.message
    if (choice?.finish_reason) finishReason = choice.finish_reason
    if (!delta) continue
    content += delta.content || ''
    reasoning += delta.reasoning_content || ''
    for (const call of delta.tool_calls || []) {
      const index = call.index ?? 0
      const current = calls[index] ||= { id: '', type: 'function', function: { name: '', arguments: '' } }
      if (call.id) current.id = call.id
      current.function.name += call.function?.name || ''
      current.function.arguments += call.function?.arguments || ''
    }
  }
  return { choices: [{ finish_reason: finishReason, message: { role: 'assistant', content, reasoning_content: reasoning || undefined, tool_calls: calls.filter(Boolean) } }] }
}

function toolOutput(value: unknown): string {
  const json = JSON.stringify(value ?? null)
  return json.length <= 24000 ? json : JSON.stringify({ truncated: true, preview: json.slice(0, 23000) })
}

export async function runAgentLoop(params: {
  protocol?: AgentProtocol
  messages: AgentWireMessage[]
  tools: AgentTool[]
  request: (body: Record<string, unknown>, signal?: AbortSignal) => Promise<any>
  execute: (name: string, args: Record<string, any>) => Promise<unknown>
  signal?: AbortSignal
  onProgress?: (calls: AgentCall[], status: string) => void
  maxRounds?: number
}): Promise<{ content: string; calls: AgentCall[] }> {
  const { tools, signal, onProgress } = params
  const messages = [...params.messages]
  const protocol = params.protocol || 'chat'
  const instructions = messages.filter((m) => m.role === 'system').map((m) => m.content).join('\n')
  const responseInput: any[] = messages.filter((m) => m.role !== 'system').map((m) => ({ role: m.role, content: m.content }))
  const calls: AgentCall[] = []
  const definitions = new Map(tools.map((t) => [t.name, t]))
  const completed = new Map<string, { result: unknown; isError: boolean }>()
  const maxRounds = params.maxRounds ?? 12
  const checkAbort = () => { if (signal?.aborted) throw new DOMException('Generation stopped', 'AbortError') }
  for (let round = 0; round <= maxRounds; round++) {
    checkAbort()
    const finalRound = round === maxRounds || calls.length >= 32
    onProgress?.([...calls], finalRound ? 'Summarizing available evidence...' : 'Evaluating request and evidence...')
    const wireTools = tools.map((t) => protocol === 'responses'
      ? { type: 'function', name: t.name, description: t.description, parameters: { ...t.inputSchema, additionalProperties: false }, strict: false }
      : { type: 'function', function: { name: t.name, description: t.description, parameters: { ...t.inputSchema, additionalProperties: false } } })
    const data = await params.request(protocol === 'responses'
      ? { instructions, input: responseInput, tools: wireTools, tool_choice: finalRound ? 'none' : 'auto', store: false, include: ['reasoning.encrypted_content'], stream: false }
      : { messages, tools: wireTools, tool_choice: finalRound ? 'none' : 'auto', stream: false }, signal)
    checkAbort()
    if (data?.error) throw new Error(data.error.message || 'Provider error')
    let requested: any[]
    let content: string
    if (protocol === 'responses') {
      if (!Array.isArray(data?.output)) throw new Error('Invalid Responses API reply')
      if (data.status === 'failed' || data.status === 'incomplete') throw new Error(`Provider response ${data.status}: ${data.incomplete_details?.reason || 'request failed'}`)
      responseInput.push(...data.output)
      requested = data.output.filter((item: any) => item.type === 'function_call').map((item: any) => ({ id: item.call_id, function: { name: item.name, arguments: item.arguments } }))
      content = visibleAgentContent(data.output.filter((item: any) => item.type === 'message').flatMap((item: any) => item.content || []))
    } else {
      const choice = data?.choices?.[0]
      if (!choice?.message) throw new Error('Provider returned no assistant message')
      if (choice.finish_reason === 'length') throw new Error('Provider output was truncated; increase the provider output limit or use a different model')
      const message = choice.message
      requested = message.tool_calls || []
      content = visibleAgentContent(message.content)
      messages.push({ ...message, role: 'assistant' }) // Preserve reasoning/signature fields for compatible reasoning models.
    }
    if (!requested.length) {
      if (!content) throw new Error('Provider returned an empty answer; select a model that supports tool calling')
      return { content, calls }
    }
    if (finalRound) throw new Error('Tool budget reached; provider ignored the final-answer instruction')
    // Sequential execution preserves dependencies and prevents drawing/backtest state races.
    for (const requestedCall of requested) {
      checkAbort()
      if (typeof requestedCall.id !== 'string' || !requestedCall.id) throw new Error('Provider returned a tool call without an ID')
      const name = requestedCall.function?.name || ''
      const call: AgentCall = { id: requestedCall.id, name, args: {}, isRunning: true }
      calls.push(call)
      const start = performance.now()
      try {
        if (calls.length > 32) throw new Error('Tool budget exhausted. Summarize existing evidence.')
        const definition = definitions.get(name)
        if (!definition) throw new Error(`Unknown tool: ${name}. Use an advertised tool name.`)
        call.args = validateToolArguments(definition, requestedCall.function?.arguments)
        const key = `${name}:${JSON.stringify(Object.entries(call.args).sort(([a], [b]) => a.localeCompare(b)))}`
        const previous = completed.get(key)
        onProgress?.(calls.map((c) => ({ ...c })), `Running ${name}...`)
        if (previous) {
          call.result = previous.result
          call.isError = previous.isError
        } else {
          call.result = await params.execute(name, call.args)
          call.isError = call.result === false || Boolean(call.result && typeof call.result === 'object' && ((call.result as any).success === false || (call.result as any).error))
          completed.set(key, { result: call.result, isError: Boolean(call.isError) })
        }
      } catch (error) {
        checkAbort()
        call.isError = true
        call.result = { error: error instanceof Error ? error.message : String(error), recoverable: true, instruction: 'Correct the arguments or use another relevant tool. Do not invent missing data.' }
      } finally {
        call.isRunning = false
        call.durationMs = Math.max(1, Math.round(performance.now() - start))
      }
      checkAbort()
      const output = toolOutput(call.result)
      if (protocol === 'responses') responseInput.push({ type: 'function_call_output', call_id: call.id, output })
      else messages.push({ role: 'tool', tool_call_id: call.id, content: output })
      onProgress?.(calls.map((c) => ({ ...c })), `Completed ${name}${call.isError ? ' with an error' : ''}`)
    }
  }
  throw new Error('Agent did not finish within its tool budget')
}
