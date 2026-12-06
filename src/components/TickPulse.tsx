import { useEffect, useState } from "react";
import { useStore } from "../lib/store";
import { px } from "../lib/format";

const WINDOW_MS = 30_000;

export function TickPulse({ active = true }: { active?: boolean }) {
  if (!active) return null;
  return <TickPulseBody />;
}

function TickPulseBody() {
  const symbol = useStore((s) => s.symbol);
  const history = useStore((s) => s.tickHistory);
  const connected = useStore((s) => s.socket.connected);
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);

  const recent = history.filter((point) => point.receivedAt >= now - 10_000 && point.receivedAt <= now + 1000);
  const latest = history[history.length - 1];
  const active = !!(connected && latest && now - latest.receivedAt < 10_000);
  const points = history.filter((point) => point.receivedAt >= now - WINDOW_MS && point.receivedAt <= now + 1000);
  // A feed gap must not turn the last known trade into an empty panel.
  const displayPoints = points.length >= 2 ? points : history.slice(-Math.min(240, history.length));
  const prices = displayPoints.map((point) => point.price);
  const min = Math.min(...prices);
  const max = Math.max(...prices);
  const padding = Math.max((max - min) * 0.15, (latest?.price ?? 1) * 0.00001);
  const low = min - padding;
  const high = max + padding;
  const start = active ? now - WINDOW_MS : (displayPoints[0]?.receivedAt ?? now - WINDOW_MS);
  const duration = active ? WINDOW_MS : Math.max(1, (displayPoints[displayPoints.length - 1]?.receivedAt ?? now) - start);
  const x = (time: number) => 36 + ((time - start) / duration) * 728;
  const y = (price: number) => 184 - ((price - low) / (high - low)) * 163;
  const trace = displayPoints.map((point, index) => `${index ? "L" : "M"} ${x(point.receivedAt)} ${y(point.price)}`).join(" ");
  const change = displayPoints.length > 1 ? latest.price - displayPoints[0].price : 0;
  const direction = change > 0 ? "up" : change < 0 ? "dn" : "muted";

  return <>
    <div className="ph"><span className="code">TICK</span>Live Price Pulse<span className="ph-r">{symbol ?? "—"} · stream</span></div>
    <div className="pulse-panel">
      <div className="pulse-summary">
        <span className={direction}>{latest ? px(latest.price) : "—"}</span>
        <span>{(recent.reduce((sum, point) => sum + (point.count ?? 1), 0) / 10).toFixed(1)} ticks/sec · last 10s</span>
        <span className={active ? "up" : "muted"}>{active ? "LIVE" : "NO RECENT TICKS"}</span>
      </div>
      {displayPoints.length < 2 ? <div className="empty">Waiting for live {symbol ?? "market"} ticks</div> : <>
        <svg className="pulse-chart" viewBox="0 0 800 220" preserveAspectRatio="none" role="img" aria-label={`Last 30 seconds of live prices for ${symbol}`}>
          {[0, 0.5, 1].map((fraction) => <line key={fraction} x1="36" x2="764" y1={21 + fraction * 163} y2={21 + fraction * 163} className="depth-gridline" />)}
          <path d={trace} className={`pulse-trace ${direction}`} />
          <circle cx={x(latest.receivedAt)} cy={y(latest.price)} r="4" className={`pulse-dot ${direction}`} />
          <text x="36" y="208" className="depth-label">−30s</text>
          <text x="764" y="208" textAnchor="end" className="depth-label">now</text>
        </svg>
        <div className="depth-footnote">{points.length} ticks received · 30-second window · {active ? "streaming" : "last tick stale (history shown)"}</div>
      </>}
    </div>
  </>;
}
