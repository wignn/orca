import { useEffect, useMemo, useRef, useState } from "react";
import {
  BookOpen,
  Check,
  Clock,
  Copy,
  ExternalLink,
  Flame,
  Globe,
  Languages,
  RefreshCw,
  Sparkles,
  TrendingDown,
  TrendingUp,
} from "lucide-react";
import { dt } from "../lib/format";
import { selectSymbol } from "../lib/data";
import { setState, useStore } from "../lib/store";
import {
  SUPPORTED_LANGUAGES,
  detectUserLocale,
  formatArticleContent,
  getAutoTranslatePreference,
  getLocalePreference,
  languageDisplayName,
  resolveEffectiveTargetLanguage,
  resolveFullArticle,
  setAutoTranslatePreference,
  setLocalePreference,
  subscribeNewsLocalePrefs,
  translateArticleBlocks,
  type DetectedLocale,
  type NewsHeadline,
  type ResolvedArticleBody,
  type TranslatedArticlePayload,
} from "../lib/news-reader";

function formatReaderDate(ts: number | null | undefined, timeZone?: string): string {
  if (ts == null) return "Time unavailable";
  try {
    const ms = ts < 1e12 ? ts * 1000 : ts;
    return new Intl.DateTimeFormat(undefined, {
      dateStyle: "medium",
      timeStyle: "short",
      ...(timeZone ? { timeZone } : {}),
    }).format(new Date(ms));
  } catch {
    return dt(ts);
  }
}

export function NewsReaderModal({ article }: { article: NewsHeadline }) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const availableSymbols = useStore((s) => s.ov?.settings?.symbols) as string[] | undefined;

  const [mode, setMode] = useState<"full" | "summary">("full");
  const [resolving, setResolving] = useState(false);
  const [resolved, setResolved] = useState<ResolvedArticleBody | null>(null);
  const [detectedLocale, setDetectedLocale] = useState<DetectedLocale | null>(null);
  const [localePref, setLocalePrefState] = useState<string>(() => getLocalePreference());
  const [autoTranslate, setAutoTranslateState] = useState<boolean>(() =>
    getAutoTranslatePreference(),
  );
  const [detectingIp, setDetectingIp] = useState(false);

  const [showTranslated, setShowTranslated] = useState(false);
  const [translating, setTranslating] = useState(false);
  const [translationError, setTranslationError] = useState<string | null>(null);
  const [translated, setTranslated] = useState<TranslatedArticlePayload | null>(null);
  const [copied, setCopied] = useState(false);
  const [imageHidden, setImageHidden] = useState(false);

  const autoTriggeredKeyRef = useRef<string>("");

  // Modal lifecycle using native <dialog> top layer + progressive closedby light-dismiss fallback.
  useEffect(() => {
    const d = dialogRef.current;
    if (!d) return;
    if (!d.open) d.showModal();
    d.setAttribute("closedby", "any");

    const onClose = () => {
      d.returnValue = "";
      setState({ modal: null });
    };
    d.addEventListener("close", onClose);

    if (!("closedBy" in HTMLDialogElement.prototype)) {
      let pressedOutside = false;
      const isOutside = (e: PointerEvent) => {
        const r = d.getBoundingClientRect();
        return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
      };
      const onPointerDown = (e: PointerEvent) => {
        pressedOutside = isOutside(e);
      };
      const onPointerUp = (e: PointerEvent) => {
        if (pressedOutside && isOutside(e)) d.close();
        pressedOutside = false;
      };
      d.addEventListener("pointerdown", onPointerDown);
      d.addEventListener("pointerup", onPointerUp);
      return () => {
        d.removeEventListener("close", onClose);
        d.removeEventListener("pointerdown", onPointerDown);
        d.removeEventListener("pointerup", onPointerUp);
      };
    }

    return () => d.removeEventListener("close", onClose);
  }, []);

  useEffect(() => {
    return subscribeNewsLocalePrefs(() => {
      setLocalePrefState(getLocalePreference());
      setAutoTranslateState(getAutoTranslatePreference());
    });
  }, []);

  useEffect(() => {
    let active = true;
    void detectUserLocale(false).then((loc) => {
      if (active) setDetectedLocale(loc);
    });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setImageHidden(false);
    setShowTranslated(false);
    setTranslated(null);
    setTranslationError(null);
    autoTriggeredKeyRef.current = "";

    const baseFormatted = formatArticleContent(article);
    if (baseFormatted.hasFullBody) {
      setResolved({
        content: article.content,
        summary: article.summary,
        sourceKind: "archive",
        blocked: false,
      });
      setResolving(false);
      return () => {
        cancelled = true;
      };
    }

    setResolved(null);
    setResolving(true);
    void resolveFullArticle(article)
      .then((res) => {
        if (!cancelled) {
          setResolved(res);
          setResolving(false);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setResolved({
            content: article.content || "",
            summary: article.summary || "",
            sourceKind: "summary-only",
            blocked: false,
          });
          setResolving(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [article.id, article.url, article.content, article.summary]);

  const effectiveArticle = useMemo(
    () => ({
      title: article.title,
      summary: resolved?.summary ?? article.summary,
      content: resolved?.content ?? article.content,
    }),
    [article.title, article.summary, article.content, resolved],
  );

  const formatted = useMemo(() => formatArticleContent(effectiveArticle), [effectiveArticle]);

  const mergedTickers = useMemo(() => {
    const combined = new Set<string>([
      ...(Array.isArray(article.symbols) ? article.symbols : []),
      ...formatted.tickers,
    ]);
    return Array.from(combined).slice(0, 6);
  }, [article.symbols, formatted.tickers]);

  const targetLang = useMemo(
    () => resolveEffectiveTargetLanguage(detectedLocale),
    [detectedLocale, localePref],
  );
  const targetLangLabel = useMemo(() => languageDisplayName(targetLang), [targetLang]);

  const resolveSwitchableSymbol = (rawSym: string): string | null => {
    if (!availableSymbols?.length) return null;
    const upper = rawSym.toUpperCase();
    return (
      availableSymbols.find((s) => s.toUpperCase() === upper) ||
      availableSymbols.find((s) => s.toUpperCase() === `${upper}_SPOT`) ||
      availableSymbols.find((s) => s.toUpperCase() === `${upper}USDT_PERP`) ||
      availableSymbols.find((s) => s.toUpperCase() === `${upper}USDT_SPOT`) ||
      null
    );
  };

  const runTranslation = async (lang: string) => {
    setTranslating(true);
    setTranslationError(null);
    try {
      const result = await translateArticleBlocks(article.id, lang, {
        title: article.title,
        summary: formatted.conciseSummary,
        bullets: formatted.summaryPoints,
        paragraphs: formatted.paragraphs,
      });
      setTranslated(result);
      setShowTranslated(true);
    } catch (err) {
      setTranslationError(err instanceof Error ? err.message : String(err));
    } finally {
      setTranslating(false);
    }
  };

  useEffect(() => {
    if (!autoTranslate || resolving) return;
    const key = `${article.id}|${targetLang}|${resolved?.sourceKind ?? "init"}`;
    if (autoTriggeredKeyRef.current === key) return;
    autoTriggeredKeyRef.current = key;
    void runTranslation(targetLang);
  }, [autoTranslate, resolving, article.id, targetLang, resolved?.sourceKind]);

  const handleToggleTranslate = () => {
    if (showTranslated) {
      setShowTranslated(false);
      return;
    }
    if (translated && translated.targetLang.toLowerCase() === targetLang.toLowerCase()) {
      setShowTranslated(true);
      return;
    }
    void runTranslation(targetLang);
  };

  const handleLanguageChange = (nextPref: string) => {
    setLocalePreference(nextPref);
    setLocalePrefState(nextPref);
    const nextLang =
      nextPref === "auto" ? detectedLocale?.languageCode || "en" : nextPref;
    if (showTranslated) {
      void runTranslation(nextLang);
    }
  };

  const handleRefreshIp = async () => {
    setDetectingIp(true);
    try {
      const loc = await detectUserLocale(true);
      setDetectedLocale(loc);
      if (localePref === "auto" && showTranslated) {
        void runTranslation(loc.languageCode);
      }
    } finally {
      setDetectingIp(false);
    }
  };

  const safeUrl = /^https?:\/\//i.test(article.url || "") ? article.url : "";

  const handleCopyUrl = () => {
    if (!safeUrl) return;
    navigator.clipboard
      ?.writeText(safeUrl)
      .then(() => {
        setCopied(true);
        setTimeout(() => setCopied(false), 1800);
      })
      .catch(() => {});
  };

  const isTranslatedActive =
    showTranslated && translated && translated.targetLang.toLowerCase() === targetLang.toLowerCase();

  const displayedTitle = isTranslatedActive ? translated.title : article.title;
  const displayedSummary = isTranslatedActive
    ? translated.summary || formatted.conciseSummary
    : formatted.conciseSummary;
  const displayedPoints = isTranslatedActive
    ? translated.bullets.length > 0
      ? translated.bullets
      : formatted.summaryPoints
    : formatted.summaryPoints;
  const displayedParagraphs = isTranslatedActive
    ? translated.paragraphs.length > 0
      ? translated.paragraphs
      : formatted.paragraphs
    : formatted.paragraphs;

  const isHighImpact = article.impact === "HIGH" || article.impact === "CRITICAL";
  const isBullish = article.sentiment === "POSITIVE" || article.sentiment === "BULLISH";
  const isBearish = article.sentiment === "NEGATIVE" || article.sentiment === "BEARISH";
  const sourceBadge =
    resolved?.sourceKind === "archive"
      ? "ARCHIVED FULL TEXT"
      : resolved?.sourceKind === "fetched"
        ? "FETCHED LIVE"
        : resolving
          ? "LOADING BODY…"
          : "SUMMARY VIEW";

  const regionSummary = detectedLocale
    ? [detectedLocale.city, detectedLocale.countryCode].filter(Boolean).join(", ")
    : "Detecting…";

  return (
    <dialog
      ref={dialogRef}
      className="news-reader-dialog"
      aria-labelledby="news-reader-title"
    >
      {/* Top Header Bar */}
      <header className="news-reader-header">
        <div className="news-reader-meta-row">
          <span className="news-reader-source">{article.source}</span>
          <span className="news-reader-sep">·</span>
          <span className="news-reader-time">
            <Clock size={12} aria-hidden="true" />
            {formatReaderDate(article.published_at, detectedLocale?.timezone)}
          </span>
          <span className="news-reader-sep">·</span>
          <span className="news-reader-badge">{formatted.readMinutes} min read</span>
          <span
            className={`news-reader-badge ${
              resolved?.sourceKind === "archive" || resolved?.sourceKind === "fetched"
                ? "ok"
                : ""
            }`}
          >
            {sourceBadge}
          </span>
          {isHighImpact && (
            <span className="news-reader-badge high">
              <Flame size={11} aria-hidden="true" />
              HIGH IMPACT
            </span>
          )}
        </div>

        <div className="news-reader-actions">
          {safeUrl && (
            <button
              type="button"
              className="kbtn mini"
              onClick={handleCopyUrl}
              title="Copy original article URL"
            >
              {copied ? <Check size={12} /> : <Copy size={12} />}
              {copied ? "COPIED" : "COPY"}
            </button>
          )}
          {safeUrl && (
            <a
              href={safeUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="kbtn mini news-reader-ext"
              title="Open original publisher page in browser"
            >
              <ExternalLink size={12} />
              OPEN SOURCE
            </a>
          )}
          <form method="dialog" style={{ margin: 0 }}>
            <button type="submit" className="kbtn mini" aria-label="Close news reader" autoFocus>
              ESC ✕
            </button>
          </form>
        </div>
      </header>

      {/* Mode & Translation Control Strip */}
      <div className="news-reader-controls">
        <div className="news-reader-mode-group" role="group" aria-label="Reading mode">
          <button
            type="button"
            className="news-context-option"
            aria-pressed={mode === "full"}
            onClick={() => setMode("full")}
          >
            <BookOpen size={12} aria-hidden="true" />
            FULL ARTICLE
          </button>
          <button
            type="button"
            className="news-context-option"
            aria-pressed={mode === "summary"}
            onClick={() => setMode("summary")}
          >
            <Sparkles size={12} aria-hidden="true" />
            SUMMARY
          </button>
        </div>

        <div className="news-reader-translate-group">
          <button
            type="button"
            className={`kbtn mini ${isTranslatedActive ? "amber" : ""}`}
            onClick={handleToggleTranslate}
            disabled={translating || resolving}
          >
            <Languages size={12} aria-hidden="true" />
            {translating
              ? "TRANSLATING…"
              : isTranslatedActive
                ? `ORIGINAL${translated.detectedSourceLang ? ` (${translated.detectedSourceLang.toUpperCase()})` : ""}`
                : `TRANSLATE → ${targetLangLabel}`}
          </button>

          <label className="news-reader-lang-label" title={`Region: ${regionSummary}`}>
            <Globe size={12} aria-hidden="true" />
            <select
              aria-label="Target translation language"
              value={localePref}
              onChange={(e) => handleLanguageChange(e.target.value)}
            >
              <option value="auto">
                Auto ({detectedLocale?.countryCode || "SYS"} · {languageDisplayName(detectedLocale?.languageCode || "en")})
              </option>
              {SUPPORTED_LANGUAGES.map((lang) => (
                <option key={lang.code} value={lang.code}>
                  {lang.nativeName} ({lang.code})
                </option>
              ))}
            </select>
          </label>

          <button
            type="button"
            className="kbtn mini"
            onClick={() => void handleRefreshIp()}
            disabled={detectingIp}
            title={`Detect region by IP (${regionSummary} · ${detectedLocale?.timezone || "UTC"})`}
            aria-label="Refresh IP region detection"
          >
            <RefreshCw size={11} className={detectingIp ? "spin-icon" : ""} />
            {detectedLocale?.countryCode || "IP"}
          </button>

          <label className="news-reader-autotr" title="Automatically translate headlines & body when opening articles">
            <input
              type="checkbox"
              checked={autoTranslate}
              onChange={(e) => {
                const checked = e.target.checked;
                setAutoTranslatePreference(checked);
                setAutoTranslateState(checked);
              }}
            />
            <span>Auto</span>
          </label>
        </div>
      </div>

      {/* Scrollable Article Content */}
      <div className="news-reader-body">
        {article.media_url && !imageHidden && (
          <div className="news-reader-hero">
            <img
              src={article.media_url}
              alt={article.title}
              referrerPolicy="no-referrer"
              onError={() => setImageHidden(true)}
            />
          </div>
        )}

        <h1 id="news-reader-title" className="news-reader-title">
          {displayedTitle}
        </h1>
        {isTranslatedActive && translated.title !== article.title && (
          <p className="news-reader-original-title">Original: {article.title}</p>
        )}

        {/* Badges & Tickers */}
        {(article.sentiment || mergedTickers.length > 0) && (
          <div className="news-reader-tags">
            {article.sentiment && (
              <span
                className={`news-reader-sentiment ${
                  isBullish ? "up" : isBearish ? "down" : "flat"
                }`}
              >
                {isBullish && <TrendingUp size={12} aria-hidden="true" />}
                {isBearish && <TrendingDown size={12} aria-hidden="true" />}
                {article.sentiment}
              </span>
            )}
            {mergedTickers.map((sym) => {
              const target = resolveSwitchableSymbol(sym);
              return target ? (
                <button
                  key={sym}
                  type="button"
                  className="kbtn mini news-reader-ticker"
                  title={`Switch chart & orderbook to ${target}`}
                  onClick={() => {
                    selectSymbol(target);
                    dialogRef.current?.close();
                  }}
                >
                  {sym}
                </button>
              ) : (
                <span key={sym} className="news-reader-ticker static">
                  {sym}
                </span>
              );
            })}
          </div>
        )}

        {translationError && (
          <div className="news-reader-notice warn" role="status">
            Translation unavailable: {translationError}
          </div>
        )}

        {isTranslatedActive && (
          <div className="news-reader-notice info">
            Translated to <b>{targetLangLabel}</b>
            {translated.detectedSourceLang ? ` from ${translated.detectedSourceLang.toUpperCase()}` : ""}
            {detectedLocale?.countryName ? ` · Region ${detectedLocale.countryName}` : ""}.
          </div>
        )}

        {resolving && (
          <div className="news-reader-notice info" role="status">
            Fetching full article body…
          </div>
        )}

        {!resolving && resolved?.blocked && (
          <div className="news-reader-notice warn">
            <span>{resolved.reason}</span>
            {safeUrl && (
              <a href={safeUrl} target="_blank" rel="noopener noreferrer" className="kbtn mini">
                Open Original Source ↗
              </a>
            )}
          </div>
        )}

        {/* Summary View OR Top Key Takeaways */}
        {mode === "summary" ? (
          <section className="news-reader-summary-box" aria-label="Article summary">
            <h2>Executive Summary</h2>
            <p className="news-reader-summary-lead">{displayedSummary}</p>
            {displayedPoints.length > 0 && (
              <>
                <h3>Key Takeaways</h3>
                <ul className="news-reader-points">
                  {displayedPoints.map((pt, i) => (
                    <li key={i}>{pt}</li>
                  ))}
                </ul>
              </>
            )}
            {formatted.hasFullBody && (
              <button
                type="button"
                className="kbtn"
                style={{ marginTop: 10 }}
                onClick={() => setMode("full")}
              >
                Read Full Article ({formatted.wordCount.toLocaleString()} words)
              </button>
            )}
          </section>
        ) : (
          <article className="news-reader-prose">
            {displayedPoints.length > 0 && displayedParagraphs.length > 1 && (
              <aside className="news-reader-keybox" aria-label="Key highlights">
                <strong>Key Points</strong>
                <ul>
                  {displayedPoints.map((pt, i) => (
                    <li key={i}>{pt}</li>
                  ))}
                </ul>
              </aside>
            )}

            {displayedParagraphs.length > 0 ? (
              displayedParagraphs.map((para, idx) => <p key={idx}>{para}</p>)
            ) : (
              <p>{displayedSummary || "Full text is not available for this wire alert."}</p>
            )}
          </article>
        )}
      </div>
    </dialog>
  );
}
