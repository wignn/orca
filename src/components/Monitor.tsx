import { Fragment, lazy, memo, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { AnalyticsSubmit } from "../lib/private-analytics-dev";
import { loadMoreNews, loadNews, openNewsReader, selectSymbol } from "../lib/data";
import { setState, useStore } from "../lib/store";
import { dailyChange, getSparkCloses, useDailyChanges } from "../lib/daily-change";
import { dt, fx, px, sg, splitSymbolLabel, ud, usd } from "../lib/format";
import { ChartHeader, PriceChart } from "./Charts";
import { LiveTVPanel } from "./LiveTV";
import { MacroCalendarPanel } from "./MacroCalendar";
import { TickPulse } from "./TickPulse";
import { FearGreedPanel } from "./FearGreed";
import UsLiquidityPanel from "./UsLiquidityPanel";
import MarketMoversPanel from "./MarketMoversPanel";
import { NewsContextFilter } from "./NewsContextFilter";
import { newsMatchesSymbol } from "../lib/news-context";
import { matchesNewsSearch } from "../lib/news-reader";
import CrossAssetMonitor from "./CrossAssetMonitor";
import GlobalMarketHeatmap from "./GlobalMarketHeatmap";
import "./monitor-layout.css";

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

export function MonitorView({ hidden, submitAnalytics }: { hidden: boolean; submitAnalytics?: AnalyticsSubmit }) {
  const connected = useStore((s) => s.socket.connected);
  const [marketPanel, setMarketPanel] = useState<'watchlist' | 'cross'>('watchlist');
  return (
    <main className="view on" style={hidden ? { display: "none" } : undefined}>
      <div className="grid-mon">
        {/* Watchlist & Cross-Asset */}
        <section className="pnl primary-pnl a-mon">
          <Ph
            code="MON"
            right={
              <>
                <span className="live" title="PIA WebSocket connection. Snapshot prices may remain visible while disconnected.">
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
            <span className="mon-title">{marketPanel === 'watchlist' ? 'Watchlist' : 'Cross-Asset Monitor'}</span>
          </Ph>
          <div className="market-panel-tabs" role="group" aria-label="Market monitor panels">
            <button type="button" aria-pressed={marketPanel === 'watchlist'} onClick={() => setMarketPanel('watchlist')}>Watchlist</button>
            <button type="button" aria-pressed={marketPanel === 'cross'} onClick={() => setMarketPanel('cross')}>Cross-Asset</button>
          </div>
          {marketPanel === 'watchlist' ? <div className="pb tight scroll" style={{ flex: 1 }}><Watchlist active={!hidden} /></div> :
            !hidden ? <div className="cross-asset-scroll" tabIndex={0} aria-label="Cross-asset observations"><CrossAssetMonitor /></div> : null}
        </section>

        {/* Realtime Chart */}
        <section className="pnl primary-pnl a-chart">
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
            <NewsFeedPanel active={!hidden} />
          </div>
        </section>

        {/* Live TV & Account Panel */}
        <section className="pnl a-acct">
          <LiveTVPanel active={!hidden} />
        </section>

        {/* Market Map */}
        <section className="pnl a-map">
          <GlobalMarketHeatmap active={!hidden} />
        </section>

        {/* L2 Orderbook */}
        <section className="pnl primary-pnl a-book">
          <BookPanel active={!hidden} />
        </section>

        <MonitorDashboard active={!hidden} />

        {/* Tape */}
        <section className="pnl a-tape">
          <Tape active={!hidden} />
        </section>

      </div>
    </main>
  );
}

export function MonitorDashboard({ active }: { active: boolean }) {
  return <section className="monitor-lower" aria-label="Market dashboard">
    <section className="pnl a-news">
      <Ph code="FGI">Fear & Greed</Ph>
      <div className="pb scroll"><FearGreedPanel /></div>
    </section>
    <section className="pnl a-stats"><TickPulse active={active} /></section>
    <section className="pnl a-perf"><MacroCalendarPanel active={active} /></section>
    <MarketMoversPanel active={active} />
    <UsLiquidityPanel active={active} />
  </section>;
}

/* ---------------------------------------------------------------- Watchlist */
const EMPTY_SPARK: number[] = [];

const Sparkline = memo(function Sparkline({ vals, w = 40, h = 14 }: { vals: number[]; w?: number; h?: number }) {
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
});

const LastCell = memo(function LastCell({ value }: { value?: string }) {
  const prev = useRef(value);
  const ref = useRef<HTMLTableCellElement>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => {
    if (timerRef.current) clearTimeout(timerRef.current);
  }, []);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el && prev.current && value && prev.current !== value) {
      if (timerRef.current) clearTimeout(timerRef.current);
      el.classList.remove("flash-up", "flash-dn");
      el.classList.add(Number(value) > Number(prev.current) ? "flash-up" : "flash-dn");
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        el.classList.remove("flash-up", "flash-dn");
      }, 120);
    }
    prev.current = value;
  }, [value]);
  return <td ref={ref} className="r watch-last">{px(value)}</td>;
});

const WatchlistRow = memo(function WatchlistRow({
  row,
  last,
  pct,
  selected,
  sparkPoints,
}: {
  row: any;
  last?: string;
  pct: number | null;
  selected: boolean;
  sparkPoints: number[];
}) {
  const { base, market } = splitSymbolLabel(row.symbol);
  const tipHeader = row.name && row.name.toUpperCase().includes(row.symbol.toUpperCase())
    ? row.name
    : row.name
      ? `${row.symbol} · ${row.name}`
      : row.symbol;
  return (
    <tr
      className={`click ${selected ? "sel" : ""}`}
      onClick={() => selectSymbol(row.symbol)}
      data-tip={`${tipHeader}\n24h High: ${px(row.high24h)} · Low: ${px(row.low24h)}\nTurnover: $${usd(row.turnover24h)}`}
    >
      <td className="sym" title={row.symbol}>
        <span className={market ? "sym-cell has-mkt" : "sym-cell"}>
          <span className="sym-base">{base}</span>
          {market && (
            <span className={`mkt-badge ${market === "PERP" ? "perp" : "spot"}`}>
              {market}
            </span>
          )}
        </span>
      </td>
      <LastCell value={last} />
      <td className={`r ${ud(pct)}`}>{sg(pct, 2, "%")}</td>
      <td className="r" style={{ paddingRight: "4px" }} title="PIA 1h candle closes (up to 24 bars)">
        {sparkPoints.length >= 2 ? <Sparkline vals={sparkPoints} w={40} h={14} /> : <span className="muted">—</span>}
      </td>
    </tr>
  );
});

function Watchlist({ active = true }: { active?: boolean }) {
  if (!active) return null;
  return <WatchlistBody />;
}

function WatchlistBody() {
  const mon = useStore((s) => s.mon);
  const ticks = useStore((s) => s.ticks);
  const symbol = useStore((s) => s.symbol);
  useDailyChanges((mon?.rows ?? []).slice(0, 30).map((row: any) => row.symbol));

  if (!mon?.rows) return <div className="empty">Loading institutional feeds…</div>;

  return (
    <table className="t watch-table">
      <thead>
        <tr>
          <th style={{ width: "34%" }}>Sym</th>
          <th className="r" style={{ width: "28%" }}>Last</th>
          <th className="r" style={{ width: "20%" }}>24h</th>
          <th className="r" style={{ width: "18%", paddingRight: "4px" }}>Spark</th>
        </tr>
      </thead>
      <tbody>
        {mon.rows.map((r: any) => {
          const t = ticks[r.symbol] ?? ticks[String(r.symbol).toUpperCase()];
          const last =
            t?.last && (!r.receivedAtMs || (t.receivedAtMs ?? 0) >= r.receivedAtMs)
              ? t.last
              : (r.last ?? t?.last);
          const pct = dailyChange(r.symbol, last) ?? t?.pct24h ?? r.pct24h ?? null;
          const sparkPoints = r.spark?.length ? r.spark : (getSparkCloses(r.symbol) ?? EMPTY_SPARK);
          return (
            <WatchlistRow
              key={r.symbol}
              row={r}
              last={last}
              pct={pct}
              selected={r.symbol === symbol}
              sparkPoints={sparkPoints}
            />
          );
        })}
      </tbody>
    </table>
  );
}

export function BookPanel({ active = true }: { active?: boolean }) {
  if (!active) return null;
  return <BookPanelBody />;
}

function BookPanelBody() {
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

export function NewsFeedPanel({ active = true }: { active?: boolean }) {
  const news = useStore((s) => s.news);
  const scope = useStore((s) => s.newsScope);
  const symbol = useStore((s) => s.symbol);
  const [search, setSearch] = useState("");
  if (!active) return null;
  const activeQuery = search || news.query;
  const headlines = (news?.headlines || []).filter(
    (item) =>
      (scope === "all" || newsMatchesSymbol(item, symbol)) &&
      matchesNewsSearch(item, search),
  );
  const searchBar = (
    <div className="monitor-news-search">
      <input
        type="search"
        value={search}
        onChange={(e) => setSearch(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void loadNews({ q: search, source: news.source, limit: 100 });
          }
        }}
        placeholder="Search wire (Enter = archive)…"
        aria-label="Search Monitor news wire"
      />
      {activeQuery && (
        <button
          type="button"
          className="mini"
          onClick={() => {
            setSearch("");
            if (news.query) void loadNews({ q: "", source: news.source, limit: 100 });
          }}
        >
          ✕
        </button>
      )}
    </div>
  );

  if (headlines.length === 0) {
    return (
      <><NewsContextFilter />{searchBar}<div className="empty" style={{ padding: "40px 10px" }}>
        {search || news.query
          ? "No headlines match this query. Press Enter to search server archive or clear."
          : scope === "symbol"
            ? `No text matches for ${symbol ?? "the active symbol"} in the loaded headlines. Select ALL NEWS for broader context.`
            : "Fetching live institutional wire…"}
      </div></>
    );
  }

  return (
    <div className="news-feed">
      <NewsContextFilter />
      {searchBar}
      {headlines.map((n: any) => {
        const published = n.published_at != null ? dt(n.published_at) : "Time unavailable";
        return (
          <button
            key={n.id}
            type="button"
            onClick={() => openNewsReader(n)}
            style={{ width: "100%", borderTop: 0, borderLeft: 0, borderRight: 0, background: "transparent", textAlign: "left", font: "inherit" }}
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
          </button>
        );
      })}
      {news.hasMore && headlines.length > 0 && (
        <div className="news-load-more">
          <span>{headlines.length} loaded</span>
          <button
            type="button"
            className="mini"
            disabled={news.loadingMore}
            onClick={() => void loadMoreNews()}
          >
            {news.loadingMore ? "LOADING…" : "LOAD MORE"}
          </button>
        </div>
      )}
    </div>
  );
}

/* ---------------------------------------------------------------- Trade Tape */
function tradeSize(size: number): string {
  if (size > 0 && size < 0.00000001) return size.toExponential(2);
  return size.toFixed(8).replace(/(\.\d*?[1-9])0+$|\.0+$/, "$1");
}

export function Tape({ active = true }: { active?: boolean }) {
  if (!active) return null;
  return <TapeBody />;
}

function TapeBody() {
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
