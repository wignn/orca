import { Fragment, memo, useLayoutEffect, useRef, useState } from "react";
import { loadNews, selectSymbol } from "../lib/data";
import { setState, useStore } from "../lib/store";
import { dailyChange, useDailyChanges } from "../lib/daily-change";
import { dt, fx, px, sg, short, ud, usd } from "../lib/format";
import { ChartHeader, PriceChart } from "./Charts";
import { LiveTVPanel } from "./LiveTV";
import { MacroCalendarPanel } from "./MacroCalendar";
import { TickPulse } from "./TickPulse";
import { FearGreedPanel } from "./FearGreed";

const Ph = ({
  code,
  children,
  right,
}: {
  code: string;
  children?: React.ReactNode;
  right?: React.ReactNode;
}) => (
  <div className="ph">
    <span className="code">{code}</span>
    {children}
    {right !== undefined && <span className="ph-r">{right}</span>}
  </div>
);

export function MonitorView({ hidden }: { hidden: boolean }) {
  const connected = useStore((s) => s.socket.connected);
  return (
    <main className="view on" style={hidden ? { display: "none" } : undefined}>
      <div className="grid-mon">
        {/* Watchlist & Cross-Asset */}
        <section className="pnl a-mon">
          <Ph
            code="MON"
            right={
              <>
                <span className="live">
                  {connected && <span className="pulse" />}
                  {connected ? "LIVE" : "OFFLINE"}
                </span>
                <button
                  className="mini"
                  style={{ padding: "0 4px" }}
                  onClick={() => setState({ modal: { kind: "universe" } })}
                  data-tip="Configure institutional watchlist universe (UNIV)"
                >
                  UNIV
                </button>
              </>
            }
          >
            <span className="mon-title">Watchlist</span>
          </Ph>
          <div className="pb tight scroll watch-scroll">
            <Watchlist />
          </div>
          <div className="ph sub">
            <span className="code">WEI</span>Cross-asset Benchmarks
            <span className="ph-r hide-compact">Treasuries · Currency · Commodities</span>
          </div>
          <div className="pb tight">
            <Macro />
          </div>
        </section>

        {/* Realtime Chart */}
        <section className="pnl a-chart">
          <ChartHeader />
          <PriceChart />
        </section>

        {/* Institutional News Intelligence Wire */}
        <section className="pnl a-kai">
          <Ph
            code="NEWS"
            right={
              <>
                <span className="live">
                  {connected && <span className="pulse" />}
                  {connected ? "WIRE" : "OFFLINE"}
                </span>
                <button
                  className="mini"
                  onClick={() => loadNews()}
                  data-tip="Fetch latest institutional news wire"
                >
                  SYNC
                </button>
              </>
            }
          >
            News Wire
          </Ph>
          <div className="pb tight scroll">
            <NewsFeedPanel />
          </div>
        </section>

        {/* Live TV & Account Panel */}
        <section className="pnl a-acct">
          <LiveTVPanel />
        </section>

        {/* Macro Calendar & Relative Performance */}
        <section className="pnl a-perf">
          <MacroCalendarPanel />
        </section>

        {/* Market Map */}
        <section className="pnl a-map">
          <Ph code="IMAP" right="PIA market snapshot">
            Global Market Map
          </Ph>
          <MarketMap />
        </section>

        {/* L2 Orderbook */}
        <section className="pnl a-book">
          <BookPanel />
        </section>

        {/* Market sentiment */}
        <section className="pnl a-news">
          <Ph code="FGI" right="feargreedchart.com">Fear & Greed Index</Ph>
          <div className="pb scroll">
            <FearGreedPanel />
          </div>
        </section>

        {/* Tape */}
        <section className="pnl a-tape">
          <Tape />
        </section>

        {/* Stats */}
        <section className="pnl a-stats">
          <TickPulse />
        </section>

      </div>
    </main>
  );
}

/* ---------------------------------------------------------------- Watchlist */
function spark(vals: number[] | undefined, w = 40, h = 14) {
  if (!vals || vals.length < 2) return null;
  const mn = Math.min(...vals),
    mx = Math.max(...vals),
    r = mx - mn || 1;
  const d = vals
    .map(
      (v, i) =>
        `${((i / (vals.length - 1)) * w).toFixed(1)},${(h - 1 - ((v - mn) / r) * (h - 2)).toFixed(1)}`
    )
    .join(" ");
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} style={{ verticalAlign: "middle" }}>
      <polyline
        points={d}
        fill="none"
        stroke={vals[vals.length - 1] >= vals[0] ? "var(--up)" : "var(--down)"}
        strokeWidth={1.25}
      />
    </svg>
  );
}

const LastCell = memo(function LastCell({ value }: { value?: string }) {
  const prev = useRef(value);
  const ref = useRef<HTMLTableCellElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el && prev.current && value && prev.current !== value) {
      el.classList.remove("flash-up", "flash-dn");
      void el.offsetWidth;
      el.classList.add(Number(value) > Number(prev.current) ? "flash-up" : "flash-dn");
    }
    prev.current = value;
  }, [value]);
  return <td ref={ref} className="r">{px(value)}</td>;
});

function Watchlist() {
  const mon = useStore((s) => s.mon);
  const ticks = useStore((s) => s.ticks);
  const symbol = useStore((s) => s.symbol);
  useDailyChanges((mon?.rows ?? []).map((row: any) => row.symbol));

  if (!mon?.rows) return <div className="empty">Loading institutional feeds…</div>;

  return (
    <table className="t watch-table">
      <thead>
        <tr>
          <th style={{ width: "26%" }}>Sym</th>
          <th className="r" style={{ width: "32%" }}>Last</th>
          <th className="r" style={{ width: "22%" }}>24h</th>
          <th className="r" style={{ width: "20%", paddingRight: "4px" }}>Spark</th>
        </tr>
      </thead>
      <tbody>
        {mon.rows.map((r: any) => {
          const t = ticks[r.symbol];
          const last = t?.last ?? r.last;
          const pct = dailyChange(r.symbol, last);
          return (
            <tr
              key={r.symbol}
              className={`click ${r.symbol === symbol ? "sel" : ""}`}
              onClick={() => selectSymbol(r.symbol)}
              data-tip={`${r.name}\n24h High: ${px(r.high24h)} · Low: ${px(r.low24h)}\nTurnover: $${usd(r.turnover24h)}`}
            >
              <td className="sym">{short(r.symbol)}</td>
              <LastCell value={last} />
              <td className={`r ${ud(pct)}`}>{sg(pct, 2, "%")}</td>
              <td className="r" style={{ paddingRight: "4px" }} title="PIA 1h candle closes (up to 24 bars)">{spark(r.spark, 40, 14) ?? <span className="muted">—</span>}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function Macro() {
  const mon = useStore((s) => s.mon);
  if (!mon?.macro) return null;
  return (
    <table className="t bench-table">
      <tbody>
        {mon.macro.map((m: any) => {
          return (
            <tr
              key={m.sym}
              className={m.targetSymbol ? "click" : ""}
              onClick={() => { if (m.targetSymbol) selectSymbol(m.targetSymbol); }}
              data-tip={m.error ? `${m.name}: ${m.error}` : `${m.name} · ${m.source}${m.stale ? " · delayed/stale" : ""}`}
            >
              <td className="sym" style={{ width: "24%" }}>{m.sym}</td>
              <td className="muted" style={{ width: "30%", overflow: "hidden", textOverflow: "ellipsis" }}>{m.name}</td>
              <td className="r" style={{ width: "26%" }} title={m.error || `${m.source}${m.stale ? " · delayed/stale" : ""}`}>{m.last == null ? "—" : fx(m.last, m.last < 10 ? 3 : 2)}{m.stale ? "*" : ""}</td>
              <td className={`r ${ud(m.pct)}`} style={{ width: "20%" }}>{sg(m.pct, 2, "%")}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function MarketMap() {
  const mon = useStore((s) => s.mon);
  const ticks = useStore((s) => s.ticks);
  const rows = (mon?.rows || []).filter((r: any) => r.last !== "" && Number.isFinite(Number(r.last)) && Number(r.last) > 0).slice(0, 10);
  useDailyChanges(rows.map((row: any) => row.symbol));
  if (!rows.length) return <div className="empty">No market prices available</div>;

  return (
    <div className="pb map-wrap">
      <svg width="100%" height="100%" viewBox="0 0 400 240" preserveAspectRatio="xMidYMid meet">
        {rows.map((r: any, idx: number) => {
          const last = ticks[r.symbol]?.last ?? r.last;
          const pct = dailyChange(r.symbol, last);
          const col = idx % 4;
          const row = Math.floor(idx / 4);
          const x = col * 100;
          const y = row * 80;
          const isUp = pct == null || pct === 0 ? null : pct > 0;
          const fill = isUp == null ? "var(--bar)" : isUp ? "var(--up-bg)" : "var(--down-bg)";
          const stroke = isUp == null ? "var(--line)" : isUp ? "var(--up)" : "var(--down)";

          return (
            <g key={r.symbol} onClick={() => selectSymbol(r.symbol)} style={{ cursor: "pointer" }}>
              <rect
                x={x + 2}
                y={y + 2}
                width={96}
                height={76}
                fill={fill}
                stroke={stroke}
                strokeWidth={1}
              />
              <text x={x + 10} y={y + 24} className="map-symbol">
                {r.symbol}
              </text>
              <text x={x + 10} y={y + 46} className="map-price">
                 {px(last)}
              </text>
              <text x={x + 10} y={y + 65} className="map-change">
                 {pct == null ? "24h —" : `24h ${sg(pct, 2, "%")}`}
              </text>
            </g>
          );
        })}
      </svg>
    </div>
  );
}

function BookPanel() {
  const book = useStore((s) => s.book);
  const [now, setNow] = useState(Date.now());
  useLayoutEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const ageMs = now - (book?.receivedAtMs ?? 0);
  const live = book?.isLive && !book.synthetic && book.depthType === "exchange_l2_snapshot" &&
    ageMs >= -5_000 && ageMs <= 10_000 &&
    (book.sourceTimestampMs ?? 0) - now <= 5_000 && now - (book.sourceTimestampMs ?? 0) <= 10_000;
  // Keep the last real exchange snapshot visible during a short feed gap,
  // but never present old levels as live depth.
  const hasExchangeBook = book?.depthType === "exchange_l2_snapshot" && !book.synthetic &&
    book.bids.length > 0 && book.asks.length > 0;
  const bids = hasExchangeBook ? book.bids : [];
  const asks = hasExchangeBook ? book.asks : [];
  const maxSize = Math.max(1, ...bids.map(([, size]) => size), ...asks.map(([, size]) => size));
  const bestBid = bids[0]?.[0];
  const bestAsk = asks[0]?.[0];
  const spread = bestBid > 0 && bestAsk > 0
    ? ((bestAsk - bestBid) / bestBid) * 10000
    : null;
  const size = (value: number) => Number(value).toLocaleString("en-US", { maximumFractionDigits: 4 });

  return (
    <div className="ladder">
      <div className="ph">
        <span className="code">{live ? "L2" : "BOOK"}</span>Order Book Depth
        <span className="ph-r">{book?.symbol ?? "—"} · {live ? `${book?.venue} ${book?.instrumentId} · ${book?.sizeUnit}` : hasExchangeBook ? "STALE · last exchange snapshot" : book?.synthetic ? "SYNTHETIC" : "UNAVAILABLE"}</span>
      </div>
      {!live && <div className="muted" style={{ padding: "10px 12px" }}>
        {hasExchangeBook ? "Last exchange snapshot shown below; waiting for fresh depth." : book?.unavailableReason ?? "No fresh exchange order book snapshot."}
      </div>}
      <table className="t ladder-table">
        <colgroup>
          <col style={{ width: "18%" }} />
          <col style={{ width: "32%" }} />
          <col style={{ width: "32%" }} />
          <col style={{ width: "18%" }} />
        </colgroup>
        <thead>
          <tr>
            <th>Bid Size {hasExchangeBook ? `(${book?.sizeUnit ?? "units"})` : ""}</th>
            <th className="r">Bid (USD)</th>
            <th>Ask (USD)</th>
            <th className="r">Ask Size {hasExchangeBook ? `(${book?.sizeUnit ?? "units"})` : ""}</th>
          </tr>
        </thead>
        <tbody>
          {asks.slice(0, 5).reverse().map(([askP, askS]: any, i: number) => (
            <tr key={`ask-${i}`} className="ask">
              <td className="muted">—</td>
              <td className="r muted">—</td>
              <td className="dn lvl">
                {px(askP)}
                <div className="bar" style={{ width: `${askS / maxSize * 100}%` }} />
              </td>
              <td className="r" title={String(askS)}>{size(askS)}</td>
            </tr>
          ))}
          <tr className="mid">
            <td colSpan={4}>
              SPREAD: <b>{!live || spread === null ? "—" : `${spread.toFixed(1)} bp`}</b>
            </td>
          </tr>
          {bids.slice(0, 5).map(([bidP, bidS]: any, i: number) => (
            <tr key={`bid-${i}`} className="bid">
              <td className="lvl">
                <span title={String(bidS)}>{size(bidS)}</span>
                <div className="bar" style={{ width: `${bidS / maxSize * 100}%` }} />
              </td>
              <td className="r up">{px(bidP)}</td>
              <td className="muted">—</td>
              <td className="r muted">—</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function NewsThumbnail({
  url,
  source,
  title,
}: {
  url?: string | null;
  source: string;
  title: string;
}) {
  const [failed, setFailed] = useState(false);

  if (url && !failed) {
    return (
      <div className="news-img-wrap">
        <img
          src={url}
          alt={title}
          className="news-img"
          loading="lazy"
          onError={() => setFailed(true)}
        />
      </div>
    );
  }

  return (
    <div className="news-img-wrap">
      <div className="news-img-fallback">
        <svg width="26" height="18" viewBox="0 0 26 18" fill="none">
          <path
            d="M2 13L7 7L13 11L20 3L24 6"
            stroke="var(--amber)"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M7 14V7M13 16V11M20 9V3"
            stroke="var(--amber-dim)"
            strokeWidth="1"
            strokeOpacity="0.4"
          />
        </svg>
        <span>{source ? source.split(" ")[0] : "WIRE"}</span>
      </div>
    </div>
  );
}

export function NewsFeedPanel() {
  const news = useStore((s) => s.news);
  const headlines = news?.headlines || [];

  if (headlines.length === 0) {
    return (
      <div className="empty" style={{ padding: "40px 10px" }}>
        Fetching live institutional wire…
      </div>
    );
  }

  return (
    <div className="news-feed">
      {headlines.map((n: any) => {
        const published = n.published_at != null ? dt(n.published_at) : "Time unavailable";
        return (
          <a
            key={n.id}
            href={n.url || undefined}
            target="_blank"
            rel="noreferrer"
            className="news-item"
            data-tip={`Source: ${n.source}\nPublished: ${published}`}
          >
            <NewsThumbnail url={n.media_url} source={n.source} title={n.title} />
            <div className="news-content">
              <div className="news-meta">
                <span className="news-source">{n.source}</span>
                <span className="news-time">· {published}</span>
                {n.impact && n.impact !== "MEDIUM" && (
                  <span className={`news-tag ${n.impact === "HIGH" ? "high" : ""}`}>
                    {n.impact}
                  </span>
                )}
              </div>
              <h4 className="news-title">{n.title}</h4>
              {n.summary && <p className="news-summary">{n.summary}</p>}
            </div>
          </a>
        );
      })}
    </div>
  );
}

/* ---------------------------------------------------------------- Trade Tape */
function tradeSize(size: number): string {
  if (size > 0 && size < 0.00000001) return size.toExponential(2);
  return size.toFixed(8).replace(/(\.\d*?[1-9])0+$|\.0+$/, "$1");
}

function Tape() {
  const symbol = useStore((s) => s.symbol) || "—";
  const liveTape = useStore((s) => s.tape);
  const category = useStore((s) => s.ov?.settings?.symbolInfo?.[s.symbol || ""]?.category);
  const normalizedSymbol = symbol.toUpperCase().replace(/[/\-_]/g, "");
  const tradeMode = String(category).toLowerCase() === "crypto" && (normalizedSymbol.endsWith("USDT") || normalizedSymbol.endsWith("USDTSPOT") || normalizedSymbol.endsWith("USDTPERP"));
  const rows = liveTape.filter((entry) => entry.kind === (tradeMode ? "trade" : "quote"));

  return (
    <>
      <div className="ph">
        <span className="code">TAPE</span>{tradeMode ? "Live Trades" : "Quote Activity"} · {symbol}
      </div>
      <div className="pb tight scroll" style={{ height: "100%", overflowX: "hidden" }}>
        <table className="t tape-table">
          <thead>
            <tr>
              <th style={{ width: "26%" }}>Time</th>
              <th style={{ width: "18%" }}>{tradeMode ? "Side" : "Bid"}</th>
              <th className="r" style={{ width: "26%" }}>{tradeMode ? "Size" : "Ask"}</th>
              <th className="r" style={{ width: "30%" }}>{tradeMode ? "Price" : "Spread / Last"}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((t) => (
              <tr key={t.id}>
                <td className="muted">{t.time}</td>
                {t.kind === "trade" ? <>
                  <td className={t.side === "BUY" ? "up" : "dn"}>{t.side}</td>
                   <td className="r">{tradeSize(t.size)}</td>
                  <td className="r">{px(t.price)}</td>
                </> : <>
                  <td>{t.bid === null ? "—" : px(t.bid)}</td>
                  <td className="r">{t.ask === null ? "—" : px(t.ask)}</td>
                  <td className="r">{t.bid !== null && t.ask !== null && t.ask >= t.bid ? `${px(t.ask - t.bid)} / ${px(t.price)}` : `— / ${px(t.price)}`}</td>
                </>}
              </tr>
            ))}
            {!rows.length && <tr><td colSpan={4} className="empty">{tradeMode ? "Waiting for live trades." : "Waiting for live quote updates."}</td></tr>}
          </tbody>
        </table>
      </div>
    </>
  );
}
