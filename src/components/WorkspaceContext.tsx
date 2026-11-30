import { setState, useStore } from "../lib/store";

export function WorkspaceContext({ researchEnabled = false }: { researchEnabled?: boolean }) {
  const symbol = useStore((s) => s.symbol);
  const auth = useStore((s) => s.auth);
  const view = useStore((s) => s.view);
  const inspectorOpen = useStore((s) => s.inspectorOpen);
  if (!auth.user || !symbol) return null;
  return <div className="workspace-context" aria-label="Linked workspace context">
    <span className="code">LINK A</span><strong>{symbol}</strong>
    <span className="workspace-context-hint">Exact instrument · Monitor / Alpha / News</span>
    <div className="seg" role="group" aria-label="Open linked workspace">
      {([{ id: "mon", label: "MONITOR" }, { id: "eval", label: "ALPHA" }, { id: "news", label: "NEWS" }] as const).map((item) => <button key={item.id} type="button" className={`kbtn ${view === item.id ? "on" : ""}`} aria-pressed={view === item.id} onClick={() => setState({ view: item.id })}>{item.label}</button>)}
      <button type="button" className={`kbtn ${inspectorOpen ? "on" : ""}`} aria-expanded={inspectorOpen} aria-controls="instrument-inspector" onClick={() => setState({ inspectorOpen: !inspectorOpen })}>OVERVIEW / ALERTS</button>
      {researchEnabled && <button type="button" className={`kbtn ${view === 'research' ? 'on' : ''}`} aria-pressed={view === 'research'} onClick={() => setState({ view: 'research' })}>RESEARCH</button>}
    </div>
  </div>;
}
