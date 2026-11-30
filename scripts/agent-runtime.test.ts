import { describe, expect, test } from 'bun:test'
import { assertToolPermission, parseProviderBody, providerEndpoint, remoteHttpOrigin, runAgentLoop, validateToolArguments, visibleAgentContent, type AgentTool } from '../src/alpha/services/agent-runtime'

const snapshot: AgentTool = { name: 'get_market_snapshot', description: 'Read quote', inputSchema: {
  type: 'object', properties: { symbol: { type: 'string' } }, required: ['symbol']
} }
const reply = (content: string) => ({ choices: [{ message: { role: 'assistant', content } }] })
const call = (id: string, args = '{"symbol":"XAUUSD"}', name = snapshot.name) => ({ id, type: 'function', function: { name, arguments: args } })
const toolReply = (...calls: any[]) => ({ choices: [{ message: { role: 'assistant', content: null, tool_calls: calls } }] })

describe('provider endpoint and output validation', () => {
  test('normalizes base URLs and complete endpoints without duplicating paths', () => {
    expect(providerEndpoint(' https://example.com/v1/ ')).toBe('https://example.com/v1/chat/completions')
    expect(providerEndpoint('https://example.com/v1/chat/completions', 'responses')).toBe('https://example.com/v1/responses')
    expect(providerEndpoint('http://localhost:11434/v1')).toBe('http://localhost:11434/v1/chat/completions')
    expect(() => providerEndpoint('http://example.com/v1')).toThrow('HTTPS')
    expect(() => providerEndpoint('https://key:secret@example.com/v1')).toThrow('credentials')
    expect(() => providerEndpoint('https://example.com/v1?api_key=secret')).toThrow('query')
  })
  test('validates required fields, types, enums and unknown arguments', () => {
    expect(validateToolArguments(snapshot, '{"symbol":" XAUUSD "}')).toEqual({ symbol: 'XAUUSD' })
    for (const args of ['[]', '{}', '{"symbol":5}', '{"symbol":""}', '{"symbol":"XAUUSD","execute":true}', '{']) {
      expect(() => validateToolArguments(snapshot, args)).toThrow()
    }
  })
  test('remote HTTP requires consent bound to the exact origin', () => {
    const base = 'http://192.0.2.10:20128/v1'
    expect(remoteHttpOrigin(base)).toBe('http://192.0.2.10:20128')
    expect(remoteHttpOrigin('http://localhost:11434')).toBeNull()
    expect(remoteHttpOrigin('https://example.com')).toBeNull()
    expect(() => providerEndpoint(base)).toThrow('HTTPS')
    expect(providerEndpoint(base, 'chat', 'http://192.0.2.10:20128')).toBe(`${base}/chat/completions`)
    expect(() => providerEndpoint(base, 'chat', 'http://192.0.2.10:20129')).toThrow('HTTPS')
    expect(() => providerEndpoint('http://other.example/v1', 'chat', 'http://192.0.2.10:20128')).toThrow('HTTPS')
    expect(() => providerEndpoint('ftp://example.com', 'chat', 'ftp://example.com')).toThrow('HTTPS')
    expect(() => providerEndpoint('http://user:secret@192.0.2.10:20128/v1', 'chat', 'http://192.0.2.10:20128')).toThrow('credentials')
  })
  test('strips private reasoning and handles text blocks', () => {
    expect(visibleAgentContent('<think>private</think>Answer')).toBe('Answer')
    expect(visibleAgentContent('<thinking>unfinished')).toBe('')
    expect(visibleAgentContent([{ type: 'text', text: 'Answer' }])).toBe('Answer')
  })
  test('assembles fragmented SSE calls and preserves real call IDs', () => {
    const stream = [
      { choices: [{ delta: { tool_calls: [{ index: 0, function: { name: 'get_market_', arguments: '{"symbol":' } }] } }] },
      { choices: [{ delta: { tool_calls: [{ index: 0, id: 'actual-id', function: { name: 'snapshot', arguments: '"XAUUSD"}' } }] } }] }
    ].map((event) => `data: ${JSON.stringify(event)}`).join('\n')
    expect(parseProviderBody(stream).choices[0].message.tool_calls[0]).toEqual(call('actual-id'))
    expect(() => parseProviderBody('<html>Wrong URL</html>')).toThrow('invalid JSON')
  })
})

describe('agent tool loop', () => {
  test('does not call tools for a greeting or duplicate the user question', async () => {
    let executed = 0
    const result = await runAgentLoop({ messages: [{ role: 'user', content: 'halo' }], tools: [snapshot],
      request: async (body) => { expect(body.messages).toEqual([{ role: 'user', content: 'halo' }]); return reply('Halo.') },
      execute: async () => { executed++; } })
    expect(result.content).toBe('Halo.')
    expect(executed).toBe(0)
  })
  test('passes tool results back with matching IDs and preserves reasoning metadata', async () => {
    let round = 0
    const result = await runAgentLoop({ messages: [{ role: 'user', content: 'harga emas?' }], tools: [snapshot],
      request: async (body) => {
        if (round++ === 0) { const response = toolReply(call('quote')); (response.choices[0].message as any).reasoning_content = 'provider metadata'; return response }
        const messages = body.messages as any[]
        expect(messages[1].reasoning_content).toBe('provider metadata')
        expect(messages[2]).toEqual({ role: 'tool', tool_call_id: 'quote', content: '{"symbol":"XAUUSD","price":2600}' })
        return reply('Emas 2,600.')
      }, execute: async () => ({ symbol: 'XAUUSD', price: 2600 }) })
    expect(result.calls[0].isError).toBe(false)
    expect(result.calls[0].durationMs).toBeGreaterThan(0)
  })
  test('returns validation and execution errors to the model for correction', async () => {
    let round = 0
    let executed = 0
    const result = await runAgentLoop({ messages: [{ role: 'user', content: 'quote' }], tools: [snapshot], request: async (body) => {
      const messages = body.messages as any[]
      if (round++ === 0) return toolReply(call('bad', 'not json'))
      if (round === 2) { expect(JSON.parse(messages.at(-1).content).recoverable).toBe(true); return toolReply(call('fixed')) }
      expect(JSON.parse(messages.at(-1).content).error).toContain('Feed unavailable')
      return reply('Data tidak tersedia.')
    }, execute: async () => { executed++; throw new Error('Feed unavailable') } })
    expect(executed).toBe(1)
    expect(result.calls.every((c) => c.isError)).toBe(true)
  })
  test('does not re-execute identical calls or duplicate chart side effects', async () => {
    let round = 0
    let executed = 0
    await runAgentLoop({ messages: [], tools: [snapshot], request: async () => round++ === 0 ? toolReply(call('a'), call('b')) : reply('Done'),
      execute: async () => { executed++; return { price: 1 } } })
    expect(executed).toBe(1)
  })
  test('rejects unknown tool names and honors final-answer budget', async () => {
    let round = 0
    const result = await runAgentLoop({ messages: [], tools: [snapshot], maxRounds: 1,
      request: async (body) => { if (round++ === 0) return toolReply(call('bad', '{}', 'execute_order')); expect(body.tool_choice).toBe('none'); return reply('Cannot execute orders.') },
      execute: async () => { throw new Error('Must not run') } })
    expect(result.calls[0].isError).toBe(true)
  })
  test('preserves Responses reasoning items and returns function_call_output', async () => {
    let round = 0
    const result = await runAgentLoop({ protocol: 'responses', messages: [{ role: 'system', content: 'Be precise' }, { role: 'user', content: 'quote' }], tools: [snapshot],
      request: async (body) => {
        if (round++ === 0) return { output: [{ type: 'reasoning', id: 'reasoning-id', encrypted_content: 'opaque' }, { type: 'function_call', call_id: 'quote', name: snapshot.name, arguments: '{"symbol":"XAUUSD"}' }] }
        expect(body.instructions).toBe('Be precise')
        expect((body.input as any[])[1].encrypted_content).toBe('opaque')
        expect((body.input as any[]).at(-1)).toEqual({ type: 'function_call_output', call_id: 'quote', output: '{"price":2600}' })
        return { output: [{ type: 'message', content: [{ type: 'output_text', text: '2600' }] }] }
      }, execute: async () => ({ price: 2600 }) })
    expect(result.content).toBe('2600')
  })
  test('aborting prevents subsequent tool side effects', async () => {
    const controller = new AbortController()
    let executed = 0
    await expect(runAgentLoop({ messages: [], tools: [snapshot], signal: controller.signal,
      request: async () => { controller.abort(); return toolReply(call('a')) }, execute: async () => { executed++; }
    })).rejects.toThrow('Generation stopped')
    expect(executed).toBe(0)
  })
})

test('chart mutation and backtest permissions require explicit requests', () => {
  expect(() => assertToolPermission('draw_level_on_chart', 'kenapa emas turun?')).toThrow()
  expect(() => assertToolPermission('draw_level_on_chart', 'jangan gambar garis')).toThrow()
  expect(() => assertToolPermission('draw_level_on_chart', 'gambarkan support emas')).not.toThrow()
  expect(() => assertToolPermission('clear_chart_drawings', 'hapus berita')).toThrow()
  expect(() => assertToolPermission('clear_chart_drawings', 'hapus garis AI')).not.toThrow()
  expect(() => assertToolPermission('run_piascript_backtest', 'analisis lengkap emas')).toThrow()
  expect(() => assertToolPermission('run_piascript_backtest', 'backtest strategi RSI')).not.toThrow()
  expect(() => assertToolPermission('run_piascript_backtest', 'jangan backtest strategi RSI')).toThrow()
})
