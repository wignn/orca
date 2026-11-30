import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { decodeUsLiquidity, formatLiquidityUsd, type UsLiquidity } from "../lib/us-liquidity";

const REFRESH = 6 * 60 * 60 * 1000;
const dateLabel = new Intl.DateTimeFormat("en-US", { month: "short", day: "numeric", timeZone: "UTC" });

export default function UsLiquidityPanel({ active }: { active: boolean }) {
  const [data, setData] = useState<UsLiquidity>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!active) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      let delay = REFRESH;
      try {
        const result = decodeUsLiquidity(await invoke("get_us_liquidity"));
        if (!cancelled) { setData(result); setError(undefined); }
        if (result.net === null) delay = 15 * 60 * 1000;
      } catch (reason) {
        if (!cancelled) setError(typeof reason === "string" ? reason : "No usable data from the liquidity sources.");
        delay = 15 * 60 * 1000;
      }
      if (!cancelled) timer = setTimeout(refresh, delay);
    }
    void refresh();
    return () => { cancelled = true; clearTimeout(timer); };
  }, [active]);
  return <section className="pnl a-liquidity" aria-labelledby="us-liquidity-heading">
    <div className="ph" id="us-liquidity-heading"><span className="code" aria-hidden="true">LIQ</span>US Liquidity
      {data && <time className="ph-r" dateTime={data.asOf}>{dateLabel.format(new Date(data.asOf))}</time>}
    </div>
    <div className="pb liquidity-body">
      {!data && <p role="status">{error ?? "Loading US liquidity…"}</p>}
      {data && <>
        <p className="liquidity-score">{data.score === null ? "FRED snapshot" : <><strong>{data.score}</strong><span>{data.label}</span></>}</p>
        <p>{data.net === null ? "Net needs all three components." : `Net ${formatLiquidityUsd(data.net)}`}{data.trend !== null && (Math.abs(data.trend) < 0.000005 ? ", flat over 4 weeks" : `, ${data.trend > 0 ? "up" : "down"} ${formatLiquidityUsd(Math.abs(data.trend))} in 4 weeks`)}</p>
        <dl className="liquidity-metrics">
          {([["Net", data.net], ["Fed B/S", data.fed], ["TGA", data.tga], ["RRP", data.rrp]] as const).map(([label, value]) => (
            <div key={label}><dt>{label}</dt><dd>{formatLiquidityUsd(value)}</dd></div>
          ))}
        </dl>
        {error && <p role="status">Last available reading</p>}
      </>}
    </div>
  </section>;
}
