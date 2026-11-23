import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type ComponentScore = { name: string; val: number; wt: number; desc?: string };
type FearGreedData = { score: number; ts?: number; components?: ComponentScore[] };

function classification(score: number) {
  return score <= 20 ? "Extreme Fear" : score <= 40 ? "Fear" : score <= 60 ? "Neutral" : score <= 80 ? "Greed" : "Extreme Greed";
}

export function FearGreedPanel() {
  const [data, setData] = useState<FearGreedData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const result = await invoke<FearGreedData>("get_market_fear_greed");
        if (!Number.isFinite(result.score) || result.score < 0 || result.score > 100) throw new Error("Invalid score");
        if (active) { setData(result); setError(null); }
      } catch (reason) {
        if (active) { setData(null); setError(String(reason)); }
      } finally {
        if (active) setLoading(false);
      }
    };
    void refresh();
    const timer = setInterval(refresh, 5 * 60_000);
    return () => { active = false; clearInterval(timer); };
  }, []);

  if (loading) return <div className="empty">Loading Fear & Greed Index…</div>;
  if (!data) return <div className="empty" title={error ?? undefined}>Fear & Greed Index unavailable{error ? ". Check source connection." : "."}</div>;

  const score = data.score;
  const components = Array.isArray(data.components) ? data.components.filter((component) =>
    typeof component.name === "string" && Number.isFinite(component.val) && component.val >= 0 && component.val <= 100) : [];
  const updated = typeof data.ts === "number" && Number.isFinite(data.ts)
    ? new Date(data.ts).toLocaleString() : "Unknown";

  return <div className="fg-panel">
    <div className="fg-score"><strong>{Math.round(score)}</strong><div><span>{classification(score)}</span><small>Market sentiment · 0–100</small></div></div>
    <div className="fg-scale" role="img" aria-label={`Fear and Greed Index: ${score} out of 100, ${classification(score)}`}>
      <span className="fg-marker" style={{ left: `${score}%` }} />
    </div>
    <div className="fg-ends"><span>Extreme Fear</span><span>Extreme Greed</span></div>
    {components.length > 0 && <div className="fg-components">
      {components.map((component, index) => <div className="fg-component" key={`${component.name}-${index}`} title={component.desc}>
        <span>{component.name}</span><div className="fg-track"><i style={{ width: `${component.val}%` }} /></div><b>{Math.round(component.val)}</b>
      </div>)}
    </div>}
    <div className="fg-source">Source: feargreedchart.com · Updated: {updated}</div>
  </div>;
}
