import { invoke } from "@tauri-apps/api/core";

export interface NewsHeadline {
  id: string;
  title: string;
  source: string;
  url: string;
  media_url: string | null;
  published_at: number | null;
  impact: string | null;
  sentiment: string | null;
  summary: string;
  content: string;
  symbols: string[];
  category?: string;
}

export interface LanguageOption {
  code: string;
  name: string;
  nativeName: string;
}

export interface DetectedLocale {
  countryCode: string;
  countryName: string;
  region: string;
  city: string;
  timezone: string;
  languageCode: string;
  languageName: string;
  source: "ip" | "system";
}

export interface TranslateResponse {
  translatedText: string;
  detectedSourceLang?: string | null;
  targetLang: string;
  provider: string;
}

export interface FetchedArticleResult {
  ok: boolean;
  blocked: boolean;
  reason?: string | null;
  title?: string | null;
  content?: string | null;
  description?: string | null;
}

export interface ResolvedArticleBody {
  content: string;
  summary: string;
  sourceKind: "archive" | "fetched" | "summary-only";
  blocked: boolean;
  reason?: string;
}

export interface FormattedArticleContent {
  bullets: string[];
  paragraphs: string[];
  conciseSummary: string;
  summaryPoints: string[];
  hasFullBody: boolean;
  wordCount: number;
  readMinutes: number;
  tickers: string[];
}

export interface TranslatedArticlePayload {
  title: string;
  summary: string;
  bullets: string[];
  paragraphs: string[];
  detectedSourceLang: string | null;
  targetLang: string;
  provider: string;
}

export const SUPPORTED_LANGUAGES: LanguageOption[] = [
  { code: "id", name: "Indonesian", nativeName: "Bahasa Indonesia" },
  { code: "en", name: "English", nativeName: "English" },
  { code: "ms", name: "Malay", nativeName: "Bahasa Melayu" },
  { code: "zh-CN", name: "Chinese (Simplified)", nativeName: "简体中文" },
  { code: "zh-TW", name: "Chinese (Traditional)", nativeName: "繁體中文" },
  { code: "ja", name: "Japanese", nativeName: "日本語" },
  { code: "ko", name: "Korean", nativeName: "한국어" },
  { code: "th", name: "Thai", nativeName: "ไทย" },
  { code: "vi", name: "Vietnamese", nativeName: "Tiếng Việt" },
  { code: "tl", name: "Filipino", nativeName: "Tagalog" },
  { code: "hi", name: "Hindi", nativeName: "हिन्दी" },
  { code: "ar", name: "Arabic", nativeName: "العربية" },
  { code: "de", name: "German", nativeName: "Deutsch" },
  { code: "fr", name: "French", nativeName: "Français" },
  { code: "es", name: "Spanish", nativeName: "Español" },
  { code: "pt", name: "Portuguese", nativeName: "Português" },
  { code: "it", name: "Italian", nativeName: "Italiano" },
  { code: "nl", name: "Dutch", nativeName: "Nederlands" },
  { code: "ru", name: "Russian", nativeName: "Русский" },
  { code: "tr", name: "Turkish", nativeName: "Türkçe" },
];

const COUNTRY_TO_LANG: Record<string, string> = {
  ID: "id",
  MY: "ms",
  BN: "ms",
  JP: "ja",
  KR: "ko",
  CN: "zh-CN",
  SG: "zh-CN",
  TW: "zh-TW",
  HK: "zh-TW",
  MO: "zh-TW",
  TH: "th",
  VN: "vi",
  PH: "tl",
  IN: "hi",
  SA: "ar",
  AE: "ar",
  EG: "ar",
  QA: "ar",
  KW: "ar",
  BH: "ar",
  OM: "ar",
  JO: "ar",
  DE: "de",
  AT: "de",
  CH: "de",
  FR: "fr",
  BE: "fr",
  LU: "fr",
  ES: "es",
  MX: "es",
  AR: "es",
  CO: "es",
  CL: "es",
  PE: "es",
  PT: "pt",
  BR: "pt",
  IT: "it",
  NL: "nl",
  RU: "ru",
  TR: "tr",
};

const LOCALE_PREF_KEY = "orca_news_locale_pref";
const AUTO_TRANSLATE_KEY = "orca_news_auto_translate";
const IP_LOCALE_CACHE_KEY = "orca_news_ip_locale_cache";
const LOCALE_EVENT = "orca-news-locale-update";
const LOCALE_CACHE_TTL_MS = 30 * 60 * 1000;

import { lruGet, lruSet } from "./lru";

const MAX_TRANSLATION_CACHE = 200;
const translationMemoryCache = new Map<string, TranslatedArticlePayload>();

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean((window as unknown as Record<string, unknown>).__TAURI_INTERNALS__);
}

export function countryCodeToLanguage(countryCode: string): string {
  const normalized = countryCode.trim().toUpperCase();
  return COUNTRY_TO_LANG[normalized] || "en";
}

export function languageDisplayName(code: string): string {
  const clean = code.trim();
  const found = SUPPORTED_LANGUAGES.find(
    (lang) => lang.code.toLowerCase() === clean.toLowerCase(),
  );
  return found ? found.nativeName : clean || "English";
}

export function getLocalePreference(): string {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(LOCALE_PREF_KEY) : null;
    if (!raw || !raw.trim() || raw === "auto") return "auto";
    return raw.trim();
  } catch {
    return "auto";
  }
}

export function setLocalePreference(pref: string): void {
  const next = pref.trim() || "auto";
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(LOCALE_PREF_KEY, next);
    }
  } catch {}
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(LOCALE_EVENT));
  }
}

export function getAutoTranslatePreference(): boolean {
  try {
    if (typeof localStorage === "undefined") return false;
    return localStorage.getItem(AUTO_TRANSLATE_KEY) === "true";
  } catch {
    return false;
  }
}

export function setAutoTranslatePreference(enabled: boolean): void {
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(AUTO_TRANSLATE_KEY, enabled ? "true" : "false");
    }
  } catch {}
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(LOCALE_EVENT));
  }
}

export function subscribeNewsLocalePrefs(listener: () => void): () => void {
  if (typeof window === "undefined") return () => {};
  const handler = () => listener();
  window.addEventListener(LOCALE_EVENT, handler);
  return () => window.removeEventListener(LOCALE_EVENT, handler);
}

export function fallbackSystemLocale(): DetectedLocale {
  const navLang =
    typeof navigator !== "undefined" && navigator.language
      ? navigator.language
      : "en-US";
  const [basePart, regionPart] = navLang.split(/[-_]/);
  const fullZh = navLang.toLowerCase().startsWith("zh-tw") || navLang.toLowerCase().startsWith("zh-hk")
    ? "zh-TW"
    : navLang.toLowerCase().startsWith("zh")
      ? "zh-CN"
      : null;
  const known = SUPPORTED_LANGUAGES.find(
    (l) => l.code.toLowerCase() === (fullZh || basePart || "").toLowerCase(),
  );
  const countryCode = regionPart ? regionPart.toUpperCase() : "";
  const langCode = known ? known.code : countryCode ? countryCodeToLanguage(countryCode) : "en";
  let timezone = "UTC";
  try {
    timezone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {}
  return {
    countryCode: countryCode || "INTL",
    countryName: countryCode || "System Locale",
    region: "",
    city: "",
    timezone,
    languageCode: langCode,
    languageName: languageDisplayName(langCode),
    source: "system",
  };
}

export function resolveEffectiveTargetLanguage(detected?: DetectedLocale | null): string {
  const pref = getLocalePreference();
  if (pref !== "auto") return pref;
  return detected?.languageCode || fallbackSystemLocale().languageCode;
}

export async function detectUserLocale(forceRefresh = false): Promise<DetectedLocale> {
  if (!forceRefresh) {
    try {
      if (typeof localStorage !== "undefined") {
        const cachedRaw = localStorage.getItem(IP_LOCALE_CACHE_KEY);
        if (cachedRaw) {
          const parsed = JSON.parse(cachedRaw) as { locale?: DetectedLocale; savedAt?: number };
          if (parsed?.locale && parsed.savedAt && Date.now() - parsed.savedAt < LOCALE_CACHE_TTL_MS) {
            return parsed.locale;
          }
        }
      }
    } catch {}
  }

  if (isTauriRuntime()) {
    try {
      const detected = await invoke<DetectedLocale>("news_detect_locale", { forceRefresh });
      if (detected?.languageCode) {
        try {
          if (typeof localStorage !== "undefined") {
            localStorage.setItem(
              IP_LOCALE_CACHE_KEY,
              JSON.stringify({ locale: detected, savedAt: Date.now() }),
            );
          }
        } catch {}
        return detected;
      }
    } catch (err) {
      console.warn("IP region detection failed via Tauri, using system fallback:", err);
    }
  } else if (typeof fetch === "function") {
    try {
      const resp = await fetch("https://ipwho.is/", { signal: AbortSignal.timeout(4000) });
      if (resp.ok) {
        const json: any = await resp.json();
        if (json?.success && typeof json.country_code === "string") {
          const code = json.country_code.toUpperCase();
          const languageCode = countryCodeToLanguage(code);
          const detected: DetectedLocale = {
            countryCode: code,
            countryName: String(json.country || code),
            region: String(json.region || ""),
            city: String(json.city || ""),
            timezone: String(json.timezone?.id || json.timezone || "UTC"),
            languageCode,
            languageName: languageDisplayName(languageCode),
            source: "ip",
          };
          try {
            if (typeof localStorage !== "undefined") {
              localStorage.setItem(
                IP_LOCALE_CACHE_KEY,
                JSON.stringify({ locale: detected, savedAt: Date.now() }),
              );
            }
          } catch {}
          return detected;
        }
      }
    } catch {}
  }

  return fallbackSystemLocale();
}

const NAMED_ENTITIES: Record<string, string> = {
  nbsp: " ",
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  rsquo: "’",
  lsquo: "‘",
  rdquo: "”",
  ldquo: "“",
  ndash: "–",
  mdash: "—",
  hellip: "…",
};

export function decodeNewsEntities(raw: string): string {
  if (!raw) return "";
  return raw
    .replace(/&([a-zA-Z]+);/g, (match, name) => NAMED_ENTITIES[name.toLowerCase()] ?? match)
    .replace(/&#(\d+);/g, (match, dec) => {
      const cp = Number.parseInt(dec, 10);
      if (!Number.isFinite(cp) || cp < 9 || cp > 0x10ffff) return match;
      try {
        return String.fromCodePoint(cp);
      } catch {
        return match;
      }
    })
    .replace(/&#x([0-9a-fA-F]+);/g, (match, hex) => {
      const cp = Number.parseInt(hex, 16);
      if (!Number.isFinite(cp) || cp < 9 || cp > 0x10ffff) return match;
      try {
        return String.fromCodePoint(cp);
      } catch {
        return match;
      }
    });
}

const CAMEL_BRAND_ALLOWLIST = new Set([
  "TradingView",
  "InvestingLive",
  "ActionForex",
  "MarketPulse",
  "ForexFactory",
  "OpenAI",
  "CoinDesk",
  "CoinTelegraph",
  "BitMart",
  "PayPal",
  "LinkedIn",
  "GitHub",
  "WhatsApp",
  "YouTube",
  "TikTok",
  "BlackRock",
  "JPMorgan",
  "MasterCard",
  "SpaceX",
]);

function cleanScrapedProse(raw: string): string {
  let text = decodeNewsEntities(raw)
    .replace(/\r\n?/g, "\n")
    // Remove Crawl4AI markdown images ![alt](url)
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    // Unwrap markdown links [label](url) -> label
    .replace(/\[([^\]]+)\]\((https?:\/\/[^)]+)\)/gi, "$1")
    // Clean redundant horizontal markdown separators
    .replace(/^\s{0,3}(?:#{1,6}\s*)/gm, "")
    .replace(/\u00a0/g, " ");

  // Insert paragraph boundary when scraped text glues period + TitleCase sentence (e.g. gain.Sustained / 163.91.Break)
  text = text.replace(
    /([a-z]{2,}|\d{2,}|[%)\]])([.!?])([A-Z][a-z]{2,})/g,
    "$1$2\n\n$3",
  );

  // Separate glued lowercase word + TitleCase heading word (e.g. "Technical outlookThe US Dollar")
  text = text.replace(
    /\b([a-z]{3,})([A-Z][a-z]{1,})\b/g,
    (full, left, right) => (CAMEL_BRAND_ALLOWLIST.has(full) ? full : `${left}\n\n${right}`),
  );

  return text.replace(/\n{3,}/g, "\n\n").trim();
}

export function extractNewsTickers(text: string): string[] {
  if (!text) return [];
  const matches = text.match(
    /\b(EUR\/USD|GBP\/USD|USD\/JPY|USD\/CHF|USD\/CAD|AUD\/USD|NZD\/USD|EUR\/GBP|EUR\/JPY|GBP\/JPY|XAU\/USD|XAG\/USD|XAUUSD|XAGUSD|EURUSD|GBPUSD|USDJPY|USDCAD|AUDUSD|NZDUSD|BTCUSDT|ETHUSDT|SOLUSDT|XRPUSDT|BTCUSD|ETHUSD|BTC|ETH|SOL|USOIL|UKOIL|XTIUSD|WTI|BRENT|DXY|SPX500|SPX|NAS100|NVDA|AAPL|TSLA)\b/gi,
  );
  if (!matches) return [];
  const deduped = new Set<string>();
  for (const item of matches) {
    deduped.add(item.replace("/", "").toUpperCase());
    if (deduped.size >= 6) break;
  }
  return Array.from(deduped);
}

export function formatArticleContent(article: {
  title?: string | null;
  summary?: string | null;
  content?: string | null;
}): FormattedArticleContent {
  const cleanTitle = cleanScrapedProse(article.title || "");
  const cleanSummary = cleanScrapedProse(article.summary || "");
  const cleanBody = cleanScrapedProse(article.content || "");

  const primary = cleanBody.length >= cleanSummary.length ? cleanBody : cleanSummary;
  const lines = primary
    .split(/\n+/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && line !== cleanTitle);

  const bullets: string[] = [];
  const paragraphs: string[] = [];

  for (const line of lines) {
    if (/^[•\-*–—]\s+/.test(line)) {
      const cleaned = line.replace(/^[•\-*–—]\s+/, "").trim();
      if (cleaned.length >= 12 && bullets.length < 4) {
        bullets.push(cleaned);
      }
      continue;
    }

    const lower = line.toLowerCase();
    const isBoilerplate =
      lower.includes("faq") && line.length < 45 ||
      lower.includes("disclaimer") && line.length < 90;
    if (isBoilerplate) continue;

    if (
      bullets.length < 3 &&
      paragraphs.length === 0 &&
      lines.length > 3 &&
      line.length >= 24 &&
      line.length <= 155
    ) {
      bullets.push(line);
      continue;
    }

    paragraphs.push(line);
  }

  // Extract fallback bullet takeaways if none were identified above.
  const summarySource = cleanSummary || paragraphs.join(" ");
  const sentences = summarySource
    .split(/(?<=[.!?])\s+/)
    .map((s) => s.trim())
    .filter((s) => s.length >= 24);

  const summaryPoints =
    bullets.length > 0
      ? bullets.slice(0, 4)
      : sentences.slice(0, 4);

  const conciseSummary =
    cleanSummary.length >= 30 && cleanSummary.toLowerCase() !== cleanTitle.toLowerCase()
      ? cleanSummary
      : sentences.slice(0, 3).join(" ").slice(0, 460) || cleanTitle;

  const hasFullBody =
    cleanBody.length >= 260 &&
    cleanBody.length > cleanTitle.length + 80;

  const combinedText = [cleanTitle, ...bullets, ...paragraphs].join(" ").trim();
  const wordCount = combinedText ? combinedText.split(/\s+/).length : 0;
  const readMinutes = Math.max(1, Math.round(wordCount / 210));
  const tickers = extractNewsTickers(`${cleanTitle} ${cleanBody || cleanSummary}`);

  return {
    bullets,
    paragraphs: paragraphs.length > 0 ? paragraphs : bullets,
    conciseSummary,
    summaryPoints,
    hasFullBody,
    wordCount,
    readMinutes,
    tickers,
  };
}

export function matchesNewsSearch(
  article: {
    title?: string | null;
    summary?: string | null;
    content?: string | null;
    source?: string | null;
    category?: string | null;
    symbols?: string[] | null;
  },
  rawQuery: string,
): boolean {
  const trimmed = rawQuery.trim().toLowerCase();
  if (!trimmed) return true;
  const tokens = trimmed.split(/\s+/).filter(Boolean);
  if (tokens.length === 0) return true;
  const haystack = [
    article.title ?? "",
    article.summary ?? "",
    article.content ?? "",
    article.source ?? "",
    article.category ?? "",
    Array.isArray(article.symbols) ? article.symbols.join(" ") : "",
  ]
    .join(" ")
    .toLowerCase();
  return tokens.every((token) => haystack.includes(token));
}

export async function resolveFullArticle(article: NewsHeadline): Promise<ResolvedArticleBody> {
  const formatted = formatArticleContent(article);
  if (formatted.hasFullBody) {
    return {
      content: article.content,
      summary: article.summary,
      sourceKind: "archive",
      blocked: false,
    };
  }

  if (isTauriRuntime() && article.id && !article.id.startsWith("news-")) {
    try {
      const detail = await invoke<Record<string, unknown>>("pia_get_news_by_id", {
        id: article.id,
      });
      const dbContent =
        (typeof detail?.content === "string" && detail.content) ||
        (typeof detail?.original_content === "string" && detail.original_content) ||
        "";
      const dbSummary =
        (typeof detail?.summary === "string" && detail.summary) || article.summary || "";
      if (formatArticleContent({ title: article.title, summary: dbSummary, content: dbContent }).hasFullBody) {
        return {
          content: dbContent,
          summary: dbSummary,
          sourceKind: "archive",
          blocked: false,
        };
      }
    } catch {}
  }

  if (isTauriRuntime() && /^https?:\/\//i.test(article.url || "")) {
    try {
      const fetched = await invoke<FetchedArticleResult>("news_fetch_article", {
        url: article.url,
      });
      if (fetched?.ok && fetched.content) {
        return {
          content: fetched.content,
          summary: article.summary || fetched.description || "",
          sourceKind: "fetched",
          blocked: false,
        };
      }
      return {
        content: article.content || "",
        summary: article.summary || fetched?.description || "",
        sourceKind: "summary-only",
        blocked: Boolean(fetched?.blocked),
        reason: fetched?.reason || undefined,
      };
    } catch (err) {
      return {
        content: article.content || "",
        summary: article.summary || "",
        sourceKind: "summary-only",
        blocked: false,
        reason: err instanceof Error ? err.message : String(err),
      };
    }
  }

  return {
    content: article.content || "",
    summary: article.summary || "",
    sourceKind: "summary-only",
    blocked: false,
  };
}

function normalizeForLineAlignment(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

export async function translateArticleBlocks(
  articleId: string,
  targetLang: string,
  payload: {
    title: string;
    summary: string;
    bullets: string[];
    paragraphs: string[];
  },
): Promise<TranslatedArticlePayload> {
  const cleanTarget = targetLang.trim() || "en";
  const cacheKey = `${articleId}|${cleanTarget}|${payload.paragraphs.length}|${payload.summary.length}`;
  const inMemory = lruGet(translationMemoryCache, cacheKey);
  if (inMemory) return inMemory;

  try {
    if (typeof sessionStorage !== "undefined") {
      const saved = sessionStorage.getItem(`orca_news_tr:${cacheKey}`);
      if (saved) {
        const parsed = JSON.parse(saved) as TranslatedArticlePayload;
        lruSet(translationMemoryCache, cacheKey, parsed, MAX_TRANSLATION_CACHE);
        return parsed;
      }
    }
  } catch {}

  if (!isTauriRuntime()) {
    throw new Error("Translation requires the ORCA Desktop runtime.");
  }

  const titleInput = normalizeForLineAlignment(payload.title);
  const hasSummary = Boolean(payload.summary.trim());
  const allBlocks: string[] = [];
  if (hasSummary) allBlocks.push(normalizeForLineAlignment(payload.summary));
  for (const b of payload.bullets) allBlocks.push(normalizeForLineAlignment(b));
  for (const p of payload.paragraphs) allBlocks.push(normalizeForLineAlignment(p));

  const bodyJoined = allBlocks.join("\n\n");
  const [titleRes, bodyRes] = await Promise.all([
    invoke<TranslateResponse>("news_translate_text", {
      text: titleInput,
      targetLang: cleanTarget,
    }),
    bodyJoined
      ? invoke<TranslateResponse>("news_translate_text", {
          text: bodyJoined,
          targetLang: cleanTarget,
        })
      : Promise.resolve<TranslateResponse>({
          translatedText: "",
          detectedSourceLang: null,
          targetLang: cleanTarget,
          provider: "none",
        }),
  ]);

  const rawLines = bodyRes.translatedText
    ? bodyRes.translatedText
        .split(/\n{2,}/)
        .map((s) => s.trim())
        .filter(Boolean)
    : [];

  let translatedSummary = "";
  let translatedBullets: string[] = [];
  let translatedParagraphs: string[] = [];

  if (rawLines.length === allBlocks.length) {
    let cursor = 0;
    if (hasSummary) {
      translatedSummary = rawLines[cursor] || "";
      cursor += 1;
    }
    translatedBullets = rawLines.slice(cursor, cursor + payload.bullets.length);
    cursor += payload.bullets.length;
    translatedParagraphs = rawLines.slice(cursor);
  } else {
    let cursor = 0;
    if (hasSummary && rawLines.length > 0) {
      translatedSummary = rawLines[0];
      cursor = 1;
    }
    const remaining = rawLines.slice(cursor);
    if (payload.bullets.length > 0 && remaining.length >= payload.bullets.length) {
      translatedBullets = remaining.slice(0, payload.bullets.length);
      translatedParagraphs = remaining.slice(payload.bullets.length);
    } else {
      translatedParagraphs = remaining.length > 0 ? remaining : [bodyRes.translatedText].filter(Boolean);
    }
  }

  const result: TranslatedArticlePayload = {
    title: titleRes.translatedText.trim() || payload.title,
    summary: translatedSummary,
    bullets: translatedBullets,
    paragraphs: translatedParagraphs,
    detectedSourceLang: bodyRes.detectedSourceLang || titleRes.detectedSourceLang || null,
    targetLang: cleanTarget,
    provider: bodyRes.provider || titleRes.provider,
  };

  lruSet(translationMemoryCache, cacheKey, result, MAX_TRANSLATION_CACHE);
  try {
    if (typeof sessionStorage !== "undefined") {
      sessionStorage.setItem(`orca_news_tr:${cacheKey}`, JSON.stringify(result));
    }
  } catch {}

  return result;
}
