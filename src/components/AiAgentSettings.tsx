import { useEffect, useState } from 'react';
import { AI_PROVIDER_PRESETS, useAiAgentStore, type AiAgentConfig } from '../alpha/stores/useAiAgentStore';
import { providerEndpoint, remoteHttpOrigin } from '../alpha/services/agent-runtime';
import './ai-agent-settings.css';

export function AiAgentSettings() {
  const { config, updateConfig, testConnection, credentialStorageError, hydrateProviderCredentials } = useAiAgentStore();
  const [draft, setDraft] = useState<AiAgentConfig>({ ...config });
  const [dirty, setDirty] = useState(false);
  const [showKey, setShowKey] = useState(false);
  const [testing, setTesting] = useState(false);
  const [status, setStatus] = useState<{ text: string; error?: boolean } | null>(null);
  const httpOrigin = remoteHttpOrigin(draft.baseUrl);

  useEffect(() => { if (!dirty) setDraft({ ...config }); }, [config, dirty]);
  const edit = (patch: Partial<AiAgentConfig>) => {
    setDraft((previous) => ({ ...previous, ...patch }));
    setDirty(true);
    setStatus(null);
  };
  const validated = (): AiAgentConfig | null => {
    try {
      providerEndpoint(draft.baseUrl, draft.protocol, draft.insecureHttpOrigin);
      if (!draft.model.trim()) throw new Error('Model is required.');
      return { ...draft, baseUrl: draft.baseUrl.trim(), model: draft.model.trim(), apiKey: draft.apiKey.trim() };
    } catch (error) {
      setStatus({ text: error instanceof Error ? error.message : 'Invalid configuration', error: true });
      return null;
    }
  };
  return (
    <section className="pnl ai-settings" id="ai-agent-settings" aria-labelledby="ai-settings-heading">
      <div className="ph"><span className="code">AI</span><span id="ai-settings-heading">AI AGENT & PROVIDER</span></div>
      <form className="ai-settings-form" onSubmit={(event) => {
        event.preventDefault();
        const next = validated();
        if (!next) return;
        updateConfig(next);
        setDirty(false);
        setStatus({ text: 'Configuration applied.' });
      }}>
        <p>Use a tool-capable OpenAI-compatible provider. No built-in answer engine or automatic fallback.</p>
        <div className="ai-settings-presets" aria-label="Provider presets">
          {Object.entries(AI_PROVIDER_PRESETS).map(([name, preset]) => (
            <button key={name} type="button" className="kbtn" disabled={testing} onClick={() => edit({ ...preset, apiKey: '', protocol: 'chat', insecureHttpOrigin: undefined })}>{name}</button>
          ))}
        </div>
        <label htmlFor="ai-endpoint">API base URL</label>
        <input id="ai-endpoint" value={draft.baseUrl} disabled={testing} autoComplete="off" spellCheck={false} onChange={(event) => edit({ baseUrl: event.target.value, insecureHttpOrigin: undefined })} placeholder="https://api.openai.com/v1" />
        {httpOrigin && <div role="group" aria-label="HTTP transport consent">
          <p>Warning: HTTP sends your API key, prompts, and tool results without encryption. HTTPS is recommended.</p>
          <label><input id="ai-allow-http" type="checkbox" disabled={testing} checked={draft.insecureHttpOrigin === httpOrigin} onChange={(event) => edit({ insecureHttpOrigin: event.target.checked ? httpOrigin : undefined })} /> Allow unencrypted HTTP to {httpOrigin}</label>
        </div>}
        <label htmlFor="ai-protocol">API protocol</label>
        <select id="ai-protocol" value={draft.protocol} disabled={testing} onChange={(event) => edit({ protocol: event.target.value as AiAgentConfig['protocol'] })}>
          <option value="chat">Chat Completions — compatible providers</option>
          <option value="responses">Responses — OpenAI / compatible gateways</option>
        </select>
        <label htmlFor="ai-model">Model ID</label>
        <input id="ai-model" value={draft.model} disabled={testing} autoComplete="off" spellCheck={false} onChange={(event) => edit({ model: event.target.value })} />
        <label htmlFor="ai-api-key">API key <button type="button" className="kbtn mini" onClick={() => setShowKey(!showKey)} aria-pressed={showKey}>{showKey ? 'Hide' : 'Show'}</button></label>
        <input id="ai-api-key" type={showKey ? 'text' : 'password'} value={draft.apiKey} disabled={testing} autoComplete="off" spellCheck={false} onChange={(event) => edit({ apiKey: event.target.value })} placeholder="Leave empty for providers that do not require authentication" />
        <p>API keys are never written to browser localStorage. Desktop uses the existing credential storage; browser keys last only for this session. Switching presets clears the draft key to avoid sending it to another provider.</p>
        <p>The selected provider receives your prompts and requested tool results. Use only an endpoint you trust. Models must support the selected API protocol and function calling.</p>
        <div className="ai-settings-actions">
          <button type="submit" className="kbtn amber" disabled={testing}>Save & apply</button>
          <button type="button" className="kbtn" disabled={testing} onClick={async () => {
            const next = validated();
            if (!next) return;
            setTesting(true);
            setStatus(null);
            try {
              const result = await testConnection(next);
              setStatus({ text: result.success ? `Connection and tool calling verified (${result.latencyMs} ms).` : result.error || 'Connection failed', error: !result.success });
            } finally { setTesting(false); }
          }}>{testing ? 'Testing tool calling…' : 'Test connection & tools'}</button>
          <button type="button" className="kbtn" disabled={testing} onClick={() => { setDraft({ ...config }); setDirty(false); setStatus(null); }}>Discard edits</button>
        </div>
        {status && <div role="status" className={status.error ? 'ai-settings-error' : 'ai-settings-success'}>{status.text}</div>}
        {credentialStorageError && <div role="alert" className="ai-settings-error">{credentialStorageError} <button type="button" className="kbtn" disabled={testing} onClick={() => { void hydrateProviderCredentials(); }}>Retry credential storage</button></div>}
      </form>
    </section>
  );
}
