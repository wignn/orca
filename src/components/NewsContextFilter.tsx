import { setState, useStore } from "../lib/store";

export function NewsContextFilter() {
  const scope = useStore((s) => s.newsScope);
  const symbol = useStore((s) => s.symbol);
  return <div className="news-context-filter" role="group" aria-label="News context filter">
    <div className="news-context-options">
      <button type="button" className="news-context-option" aria-pressed={scope === "all"} onClick={() => setState({ newsScope: "all" })}>ALL NEWS</button>
      <button type="button" className="news-context-option" aria-pressed={scope === "symbol"} disabled={!symbol} onClick={() => setState({ newsScope: "symbol" })} title="Text relevance only; not provider-certified instrument coverage">TEXT MATCH</button>
    </div>
    <span className="news-context-symbol" title={symbol ?? "No active symbol"}>{symbol ?? "NO SYMBOL"}</span>
  </div>;
}
