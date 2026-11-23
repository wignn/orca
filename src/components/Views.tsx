import { dt } from "../lib/format";
import { useStore } from "../lib/store";
import { NewsThumbnail } from "./Monitor";
import { SocialFeedPanel } from "./SocialFeed";

export function EvalView() {
  return <main className="view on"><div className="toolbar"><span className="code">EVAL</span><b>Model evaluation</b></div>
    <section className="pnl"><div className="ph"><span className="code">DATA</span>Calibration metrics</div>
      <div className="empty">No evaluation data source is connected. Brier scores, win rates, and model performance are unavailable.</div>
    </section></main>;
}

export function TradesView() {
  return <main className="view on"><div className="toolbar"><span className="code">TRADES</span><b>Executions</b></div>
    <section className="pnl"><div className="ph"><span className="code">FILLS</span>Execution log</div>
      <div className="empty">No execution history is connected. Market ticks are not orders or fills.</div>
    </section></main>;
}

export function NewsView() {
  const headlines = useStore((s) => s.news.headlines);
  return <main className="view on news-view">
    <div className="news-view-heading">
      <div><h1>News & market conversation</h1><p>Headlines and posts, side by side.</p></div>
      <span className="news-view-count">{headlines.length} headlines</span>
    </div>
    <div className="news-columns">
      <section className="pnl news-view-panel news-wire" aria-label="News wire">
        <div className="ph"><span className="code">NEWS</span>News wire<span className="ph-r">LATEST FIRST</span></div>
        <div className="pb scroll news-feed">
          {!headlines.length && <div className="empty">No headlines available. Check the news connection.</div>}
          {headlines.map((n: any, index: number) => <a className="news-item" key={`${n.id ?? n.url ?? "headline"}-${index}`} href={n.url || undefined} target="_blank" rel="noopener noreferrer">
            <NewsThumbnail url={n.media_url} source={n.source} title={n.title} />
            <div className="news-content"><div className="news-meta"><span className="news-source">{n.source}</span><span className="news-time">{n.published_at == null ? "—" : dt(n.published_at)}</span></div>
              <h2 className="news-title">{n.title}</h2>{n.summary && <p className="news-summary">{n.summary}</p>}</div>
          </a>)}
        </div>
      </section>
      <section className="pnl news-view-panel news-social" aria-label="X posts"><SocialFeedPanel /></section>
    </div>
  </main>;
}

export function LogView() {
  const socket = useStore((s) => s.socket);
  return <main className="view on"><div className="toolbar"><span className="code">LOG</span><b>Connection status</b></div>
    <section className="pnl"><div className="ph"><span className="code">STATUS</span>Live feed</div>
      <div className="pb">WebSocket: {socket.connected ? "Connected" : "Disconnected"}<br />Messages: {socket.msgs.toLocaleString()}<br />Last message: {socket.lastMsg ? dt(socket.lastMsg) : "—"}<br />Error: {socket.error || "—"}
        <p className="muted">Server log streaming is not connected.</p></div>
    </section></main>;
}
