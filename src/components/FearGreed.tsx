import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { decodeMarketSentiment, updateSentimentFeed, type ComponentScore, type MarketSentiment, type SentimentFeed } from "../lib/fear-greed";

function classification(score: number) {
  return score <= 20 ? "Extreme Fear" : score <= 40 ? "Fear" : score <= 60 ? "Neutral" : score <= 80 ? "Greed" : "Extreme Greed";
}

const loadMarket = async (): Promise<MarketSentiment> => decodeMarketSentiment(await invoke("get_market_fear_greed"));

export function FearGreedPanel() {
  const [feed, setFeed] = useState<SentimentFeed<MarketSentiment>>({ state: "loading" });

  useEffect(() => {
    let active = true;
    let inFlight = false;
    const refresh = async () => {
      if (inFlight) return;
      inFlight = true;
      try {
        const value = await loadMarket();
        if (active) setFeed((previous) => updateSentimentFeed(previous, { status: "fulfilled", value }));
      } catch (reason) {
        if (active) setFeed((previous) => updateSentimentFeed(previous, { status: "rejected", reason }));
      } finally {
        inFlight = false;
      }
    };
    void refresh();
    const timer = setInterval(() => { if (!document.hidden) void refresh(); }, 5 * 60_000);
    return () => { active = false; clearInterval(timer); };
  }, []);

  if (feed.state === "loading") {
    return <div className="empty">Loading Fear & Greed Index…</div>;
  }
  if (feed.state === "unavailable") {
    return <div className="empty" role="alert">{feed.error}</div>;
  }

  const { value } = feed;
  const score = value.score;
  const components = value.components || [];
  const updated = value.timestamp
    ? new Date(value.timestamp).toISOString().replace("T", " ").slice(0, 19) + " UTC"
    : "Live";

  return (
    <div className="fg-panel" aria-label="Market Fear and Greed Index">
      <div className="fg-score">
        <strong>{Math.round(score)}</strong>
        <div>
          <span>{classification(score)}</span>
          <small>Market sentiment · 0–100</small>
        </div>
      </div>
      <div
        className="fg-scale"
        role="img"
        aria-label={`Fear and Greed Index: ${score} out of 100, ${classification(score)}`}
      >
        <span className="fg-marker" style={{ left: `${score}%` }} />
      </div>
      <div className="fg-ends">
        <span>Extreme Fear</span>
        <span>Extreme Greed</span>
      </div>
      {components.length > 0 && (
        <div className="fg-components">
          {components.map((part, index) => (
            <div className="fg-component" key={`${part.name}-${index}`} title={part.desc}>
              <span>{part.name}</span>
              <div className="fg-track">
                <i style={{ width: `${part.val}%` }} />
              </div>
              <b>{Math.round(part.val)}</b>
            </div>
          ))}
        </div>
      )}
      {feed.state === "stale" && <p role="status" style={{ margin: "4px 0", color: "var(--muted)", fontSize: "10px" }}>Showing last available reading.</p>}
    </div>
  );
}
