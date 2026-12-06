import { useEffect, useMemo, useRef, useState } from "react";
import { ExternalLink, Globe, Search, X } from "lucide-react";
import { dt } from "../lib/format";
import { loadMoreNews, loadNews, loadNewsSources, openNewsReader } from "../lib/data";
import { setState, useStore } from "../lib/store";
import { NewsThumbnail } from "./Monitor";
import { SocialFeedPanel } from "./SocialFeed";
import { NewsContextFilter } from "./NewsContextFilter";
import { newsMatchesSymbol } from "../lib/news-context";
import {
  SUPPORTED_LANGUAGES,
  detectUserLocale,
  formatArticleContent,
  getLocalePreference,
  languageDisplayName,
  matchesNewsSearch,
  setLocalePreference,
  subscribeNewsLocalePrefs,
  type DetectedLocale,
} from "../lib/news-reader";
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
  const news = useStore((s) => s.news);
  const scope = useStore((s) => s.newsScope);
  const symbol = useStore((s) => s.symbol);

  const [searchInput, setSearchInput] = useState<string>(() => news.query);
  const [quickFilter, setQuickFilter] = useState<"all" | "high" | "full">("all");
  const [detectedLocale, setDetectedLocale] = useState<DetectedLocale | null>(null);
  const [localePref, setLocalePrefState] = useState<string>(() => getLocalePreference());

  useEffect(() => {
    setSearchInput(news.query);
  }, [news.query]);

  useEffect(() => {
    void loadNewsSources();
    let active = true;
    void detectUserLocale(false).then((loc) => {
      if (active) setDetectedLocale(loc);
    });
    const unsub = subscribeNewsLocalePrefs(() => setLocalePrefState(getLocalePreference()));
    return () => {
      active = false;
      unsub();
    };
  }, []);

  useEffect(() => {
    if (searchInput === news.query) return;
    const timer = setTimeout(() => {
      void loadNews({ q: searchInput, source: news.source, limit: 100 });
    }, 350);
    return () => clearTimeout(timer);
  }, [searchInput, news.query, news.source]);

  const headlines = useMemo(() => {
    return news.headlines.filter((item) => {
      if (scope === "symbol" && !newsMatchesSymbol(item, symbol)) return false;
      if (quickFilter === "high" && item.impact !== "HIGH" && item.impact !== "CRITICAL") return false;
      if (quickFilter === "full" && !formatArticleContent(item).hasFullBody) return false;
      if (!matchesNewsSearch(item, searchInput)) return false;
      return true;
    });
  }, [news.headlines, scope, symbol, quickFilter, searchInput]);

  const activeRegionLabel = detectedLocale
    ? `${detectedLocale.countryCode} · ${languageDisplayName(detectedLocale.languageCode)}`
    : "Detecting IP…";

  return (
    <main className="view on news-view">
      <div className="news-view-heading">
        <div>
          <h1>News & market conversation</h1>
          <p>Search full news archive, read full scraped articles, or translate to your local region.</p>
        </div>
        <span className="news-view-count">
          {headlines.length}
          {news.total && news.total > headlines.length ? ` of ${news.total.toLocaleString()}` : ""} headlines
        </span>
      </div>

      <div className="news-toolbar" role="search" aria-label="News archive search and filters">
        <div className="news-search-wrap">
          <Search size={13} aria-hidden="true" style={{ color: "var(--muted)", flexShrink: 0 }} />
          <input
            type="search"
            value={searchInput}
            onChange={(e) => setSearchInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void loadNews({ q: searchInput, source: news.source, limit: 100 });
              }
            }}
            placeholder="Search all news (headline, body, source, ticker)…"
            aria-label="Search all news"
          />
          {searchInput && (
            <button
              type="button"
              className="news-search-clear"
              aria-label="Clear news search"
              onClick={() => {
                setSearchInput("");
                void loadNews({ q: "", source: news.source, limit: 100 });
              }}
            >
              <X size={12} />
            </button>
          )}
        </div>

        <select
          className="news-source-select"
          aria-label="Filter by news source"
          value={news.source}
          onChange={(e) => {
            void loadNews({ q: searchInput, source: e.target.value, limit: 100 });
          }}
        >
          <option value="">All Sources</option>
          {news.sources.map((src) => (
            <option key={src} value={src}>
              {src}
            </option>
          ))}
        </select>

        <div className="news-filter-pills" role="group" aria-label="Quick article filters">
          <button
            type="button"
            className={`news-context-option`}
            aria-pressed={quickFilter === "all"}
            onClick={() => setQuickFilter("all")}
          >
            ALL
          </button>
          <button
            type="button"
            className="news-context-option"
            aria-pressed={quickFilter === "high"}
            onClick={() => setQuickFilter("high")}
          >
            HIGH IMPACT
          </button>
          <button
            type="button"
            className="news-context-option"
            aria-pressed={quickFilter === "full"}
            onClick={() => setQuickFilter("full")}
          >
            FULL TEXT
          </button>
        </div>

        <label className="news-region-select" title="Translation target language (Auto uses IP geolocation)">
          <Globe size={13} aria-hidden="true" />
          <select
            aria-label="Preferred news translation language"
            value={localePref}
            onChange={(e) => {
              setLocalePreference(e.target.value);
              setLocalePrefState(e.target.value);
            }}
          >
            <option value="auto">Auto ({activeRegionLabel})</option>
            {SUPPORTED_LANGUAGES.map((lang) => (
              <option key={lang.code} value={lang.code}>
                {lang.nativeName}
              </option>
            ))}
          </select>
        </label>
      </div>

      <NewsContextFilter />

      <div className="news-columns">
        <section className="pnl news-view-panel news-wire" aria-label="News wire">
          <div className="ph">
            <span className="code">NEWS</span>News wire
            <span className="ph-r">
              {news.loading ? "SEARCHING ARCHIVE…" : "CLICK TO READ & TRANSLATE"}
            </span>
          </div>
          <div className="pb scroll news-feed">
            {!headlines.length && !news.loading && (
              <div className="empty">
                {scope === "symbol"
                  ? `No text matches for ${symbol ?? "the active symbol"} in the matching headlines. Select ALL NEWS for broader context.`
                  : searchInput || news.source
                    ? "No news articles match this search/filter. Try broader keywords or clear the source filter."
                    : "No headlines available. Check the news connection."}
              </div>
            )}
            {headlines.map((n, index) => {
              const safeUrl = /^https?:\/\//i.test(n.url || "") ? n.url : "";
              const hasFull = formatArticleContent(n).hasFullBody;
              return (
                <article className="news-item" key={`${n.id ?? n.url ?? "headline"}-${index}`}>
                  <button
                    type="button"
                    className="news-item-btn"
                    onClick={() => openNewsReader(n)}
                  >
                    <NewsThumbnail url={n.media_url} source={n.source} title={n.title} />
                    <div className="news-content">
                      <div className="news-meta">
                        <span className="news-source">{n.source}</span>
                        <span className="news-time">{n.published_at == null ? "—" : dt(n.published_at)}</span>
                        {n.impact && n.impact !== "MEDIUM" && (
                          <span className={`news-tag ${n.impact === "HIGH" || n.impact === "CRITICAL" ? "high" : ""}`}>
                            {n.impact}
                          </span>
                        )}
                        {n.sentiment && n.sentiment !== "NEUTRAL" && (
                          <span className={`news-sentiment-badge ${n.sentiment === "POSITIVE" ? "up" : n.sentiment === "NEGATIVE" ? "down" : ""}`}>
                            {n.sentiment}
                          </span>
                        )}
                        {hasFull && <span className="news-full-badge">FULL TEXT</span>}
                      </div>
                      <h2 className="news-title">{n.title}</h2>
                      {n.summary && <p className="news-summary">{n.summary}</p>}
                    </div>
                  </button>
                  {safeUrl && (
                    <a
                      href={safeUrl}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="news-item-ext"
                      title="Open original source in browser"
                      aria-label={`Open original article: ${n.title}`}
                    >
                      <ExternalLink size={12} />
                    </a>
                  )}
                </article>
              );
            })}

            {headlines.length > 0 && (
              <div className="news-load-more">
                <span>
                  Showing {headlines.length}
                  {news.total ? ` of ${news.total.toLocaleString()}` : ""} articles
                  {!news.hasMore && !news.total && " · Use Search or Source filter to query the full archive"}
                </span>
                {news.hasMore && (
                  <button
                    type="button"
                    className="kbtn mini amber"
                    disabled={news.loadingMore}
                    onClick={() => void loadMoreNews()}
                  >
                    {news.loadingMore ? "LOADING MORE…" : "LOAD MORE NEWS"}
                  </button>
                )}
              </div>
            )}
          </div>
        </section>
        <section className="pnl news-view-panel news-social" aria-label="X posts"><SocialFeedPanel /></section>
      </div>
    </main>
  );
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
            background: "var(--log-bg)",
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
                        borderBottom: "1px solid var(--log-row-line)",
                        background: isErr ? "var(--down-bg)" : isWarn ? "var(--warn-bg)" : "transparent",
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
