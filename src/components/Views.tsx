import { useEffect, useMemo, useRef, useState } from "react";
import { dt } from "../lib/format";
import { useStore } from "../lib/store";
import { NewsThumbnail } from "./Monitor";
import { SocialFeedPanel } from "./SocialFeed";
import { NewsContextFilter } from "./NewsContextFilter";
import { newsMatchesSymbol } from "../lib/news-context";
import { getLogs, clearLogs, subscribeLogs, type LogEntry, type LogCategory, type LogLevel } from "../lib/logger";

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
  const loadedHeadlines = useStore((s) => s.news.headlines);
  const scope = useStore((s) => s.newsScope);
  const symbol = useStore((s) => s.symbol);
  const headlines = loadedHeadlines.filter((item: any) => scope === "all" || newsMatchesSymbol(item, symbol));
  return <main className="view on news-view">
    <div className="news-view-heading">
      <div><h1>News & market conversation</h1><p>Headlines and posts, side by side.</p></div>
      <span className="news-view-count">{headlines.length} headlines</span>
    </div>
    <NewsContextFilter />
    <div className="news-columns">
      <section className="pnl news-view-panel news-wire" aria-label="News wire">
        <div className="ph"><span className="code">NEWS</span>News wire<span className="ph-r">LATEST FIRST</span></div>
        <div className="pb scroll news-feed">
          {!headlines.length && <div className="empty">{scope === "symbol" ? `No text matches for ${symbol ?? "the active symbol"} in the loaded headlines. Select ALL NEWS for broader context.` : "No headlines available. Check the news connection."}</div>}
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
  const [entries, setEntries] = useState<LogEntry[]>(() => getLogs());
  const [filterCat, setFilterCat] = useState<"ALL" | LogCategory | "ERRORS">("ALL");
  const [search, setSearch] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    return subscribeLogs((newEntry) => {
      if (newEntry === null) {
        setEntries([]);
      } else {
        setEntries(getLogs());
      }
    });
  }, []);

  useEffect(() => {
    if (autoScroll && scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [entries, autoScroll]);

  const filtered = useMemo(() => {
    return entries.filter((item) => {
      if (filterCat === "ERRORS" && item.level !== "error" && item.level !== "warn") return false;
      if (filterCat !== "ALL" && filterCat !== "ERRORS" && item.category !== filterCat) return false;
      if (search.trim()) {
        const q = search.toLowerCase();
        return item.msg.toLowerCase().includes(q) || item.category.toLowerCase().includes(q);
      }
      return true;
    });
  }, [entries, filterCat, search]);

  const copyLogs = () => {
    const text = filtered.map((e) => {
      const time = new Date(e.ts).toISOString().slice(11, 23);
      return `[${time}] [${e.level.toUpperCase()}] [${e.category}] ${e.msg}`;
    }).join("\n");
    navigator.clipboard?.writeText(text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    }).catch(() => {});
  };

  const errorCount = useMemo(() => entries.filter((e) => e.level === "error").length, [entries]);

  return (
    <main className="view on" style={{ display: "flex", flexDirection: "column", height: "calc(100vh - 80px)", overflow: "hidden" }}>
      <div className="toolbar" style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
        <span className="code">LOG</span>
        <b>Institutional System Stream Console</b>
        <span className="muted hide-compact">· Realtime IPC & Gateway Activity</span>

        <div className="ph-r" style={{ marginLeft: "auto", display: "flex", gap: 6, alignItems: "center" }}>
          <button
            type="button"
            className="kbtn mini"
            onClick={() => setAutoScroll((v) => !v)}
            title="Toggle automatic bottom scroll"
          >
            {autoScroll ? "● AUTO-SCROLL ON" : "○ AUTO-SCROLL PAUSED"}
          </button>
          <button
            type="button"
            className="kbtn mini"
            onClick={copyLogs}
            title="Copy filtered logs to clipboard"
          >
            {copied ? "✓ COPIED" : "COPY"}
          </button>
          <button
            type="button"
            className="kbtn mini"
            onClick={clearLogs}
            title="Clear current log buffer"
          >
            CLEAR
          </button>
        </div>
      </div>

      <section className="pnl" style={{ flex: 1, display: "flex", flexDirection: "column", minHeight: 0, marginTop: 4 }}>
        <div className="ph" style={{ display: "flex", alignItems: "center", gap: 8, padding: "0 8px" }}>
          <div className="seg" role="tablist" aria-label="Log category filter">
            {(["ALL", "SYSTEM", "MARKET", "IPC", "AUDIO", "ERRORS"] as const).map((cat) => (
              <button
                key={cat}
                type="button"
                className={`kbtn ${filterCat === cat ? "on" : ""}`}
                style={{ fontSize: "10px", padding: "1px 6px" }}
                onClick={() => setFilterCat(cat)}
              >
                {cat}
                {cat === "ERRORS" && errorCount > 0 && <span style={{ color: "var(--down)", marginLeft: 3 }}>({errorCount})</span>}
              </button>
            ))}
          </div>

          <input
            type="text"
            placeholder="Filter stream logs..."
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            style={{
              background: "var(--bg)",
              color: "var(--text)",
              border: "1px solid var(--line)",
              fontSize: "11px",
              padding: "2px 8px",
              height: "18px",
              width: "180px",
              fontFamily: "var(--mono)",
            }}
          />

          <span className="ph-r" style={{ marginLeft: "auto", fontSize: "10px" }}>
            Showing {filtered.length} of {entries.length} events · WS: <b style={{ color: socket.connected ? "var(--up)" : "var(--down)" }}>{socket.connected ? "ONLINE" : "OFFLINE"}</b>
          </span>
        </div>

        <div
          ref={scrollRef}
          className="pb scroll"
          style={{
            flex: 1,
            background: "#050608",
            font: "11px/1.45 var(--mono)",
            padding: "8px 10px",
            userSelect: "text",
          }}
        >
          {filtered.length === 0 ? (
            <div className="empty" style={{ paddingTop: 40 }}>
              No log events matching current filters.
            </div>
          ) : (
            <table style={{ width: "100%", borderCollapse: "collapse", tableLayout: "fixed" }}>
              <colgroup>
                <col style={{ width: "95px" }} />
                <col style={{ width: "65px" }} />
                <col style={{ width: "70px" }} />
                <col style={{ width: "auto" }} />
              </colgroup>
              <tbody>
                {filtered.map((item) => {
                  const time = new Date(item.ts).toISOString().slice(11, 23);
                  const isErr = item.level === "error";
                  const isWarn = item.level === "warn";
                  const levelColor = isErr ? "var(--down)" : isWarn ? "var(--amber)" : "var(--muted)";
                  return (
                    <tr
                      key={item.id}
                      style={{
                        borderBottom: "1px solid rgba(255,255,255,0.03)",
                        background: isErr ? "rgba(224, 108, 117, 0.08)" : isWarn ? "rgba(255, 158, 50, 0.04)" : "transparent",
                      }}
                    >
                      <td style={{ color: "var(--muted)", whiteSpace: "nowrap", padding: "2px 6px 2px 0", fontSize: "10.5px" }}>
                        {time}
                      </td>
                      <td style={{ color: levelColor, fontWeight: 600, fontSize: "10px", whiteSpace: "nowrap" }}>
                        [{item.level.toUpperCase()}]
                      </td>
                      <td style={{ color: "var(--amber-dim)", fontSize: "10px", whiteSpace: "nowrap" }}>
                        {item.category}
                      </td>
                      <td
                        style={{
                          color: isErr ? "var(--down)" : "var(--text)",
                          wordBreak: "break-all",
                          padding: "2px 0",
                        }}
                      >
                        {item.msg}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>
      </section>
    </main>
  );
}
