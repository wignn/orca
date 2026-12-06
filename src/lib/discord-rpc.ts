import { invoke } from "@tauri-apps/api/core";
import { px, splitSymbolLabel } from "./format";

export const DISCORD_RPC_PREFS_KEY = "orca_discord_rpc_prefs";

export type DiscordRpcPrefs = {
  enabled: boolean;
  hideSymbol: boolean;
};

export type DiscordRpcStatus = {
  enabled: boolean;
  connected: boolean;
  status: "connected" | "not_detected" | "disabled";
};

export type AlphaQuoteSnapshot = {
  price?: number | string | null;
  pct24h?: number | null;
  live?: boolean;
};

const DEFAULT_PREFS: DiscordRpcPrefs = {
  enabled: true,
  hideSymbol: false,
};

// Verified 200-OK PNG icons on jsDelivr (Discord RPC rejects SVGs and broken URLs with a `?`).
const CRYPTO_PNG_ICONS = new Set([
  "BTC", "ETH", "SOL", "XRP", "BNB", "DOGE", "ADA", "AVAX", "LINK", "SUI",
  "TON", "LTC", "DOT", "NEAR", "UNI", "ARB", "OP", "HYPE", "PEPE", "TRX",
]);
const FOREX_PNG_ICONS = new Set([
  "XAU", "XAG", "EUR", "GBP", "USD", "JPY", "AUD", "CHF", "NZD",
]);
const EQUITY_PNG_ICONS = new Set([
  "AAPL", "NVDA", "TSLA", "MSFT", "AMZN", "GOOGL", "META",
]);

const prefListeners = new Set<() => void>();
const statusListeners = new Set<(status: DiscordRpcStatus) => void>();

let alphaContext: { symbol: string | null; tf: string | null } = {
  symbol: null,
  tf: null,
};
let alphaQuoteReader: (() => AlphaQuoteSnapshot) | null = null;
let lastSyncKey = "";
let lastStatus: DiscordRpcStatus | null = null;

function notifyPrefListeners() {
  for (const listener of prefListeners) {
    try {
      listener();
    } catch {
      // Ignore subscriber errors during React unmount/HMR transitions.
    }
  }
}

function notifyStatusListeners(status: DiscordRpcStatus) {
  lastStatus = status;
  for (const listener of statusListeners) {
    try {
      listener(status);
    } catch {
      // Ignore subscriber errors.
    }
  }
}

export function getDiscordRpcPrefs(): DiscordRpcPrefs {
  if (typeof localStorage === "undefined") return { ...DEFAULT_PREFS };
  try {
    const raw = localStorage.getItem(DISCORD_RPC_PREFS_KEY);
    if (!raw) return { ...DEFAULT_PREFS };
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return { ...DEFAULT_PREFS };
    return {
      enabled: typeof parsed.enabled === "boolean" ? parsed.enabled : DEFAULT_PREFS.enabled,
      hideSymbol: typeof parsed.hideSymbol === "boolean" ? parsed.hideSymbol : DEFAULT_PREFS.hideSymbol,
    };
  } catch {
    return { ...DEFAULT_PREFS };
  }
}

export function setDiscordRpcPrefs(patch: Partial<DiscordRpcPrefs>): DiscordRpcPrefs {
  const next: DiscordRpcPrefs = {
    ...getDiscordRpcPrefs(),
    ...patch,
  };
  if (typeof localStorage !== "undefined") {
    try {
      localStorage.setItem(DISCORD_RPC_PREFS_KEY, JSON.stringify(next));
    } catch {
      // Storage may be unavailable; in-memory session listeners still update.
    }
  }
  notifyPrefListeners();
  return next;
}

export function subscribeDiscordRpcPrefs(listener: () => void): () => void {
  prefListeners.add(listener);
  return () => {
    prefListeners.delete(listener);
  };
}

export function subscribeDiscordRpcStatus(listener: (status: DiscordRpcStatus) => void): () => void {
  statusListeners.add(listener);
  if (lastStatus) {
    try {
      listener(lastStatus);
    } catch {
      // Ignore subscriber errors.
    }
  }
  return () => {
    statusListeners.delete(listener);
  };
}

export function getAlphaPresenceContext(): { symbol: string | null; tf: string | null } {
  return { ...alphaContext };
}

export function setAlphaPresenceContext(symbol: string | null, tf: string | null): void {
  const cleanSym = symbol?.trim() || null;
  const cleanTf = tf?.trim() || null;
  if (alphaContext.symbol === cleanSym && alphaContext.tf === cleanTf) return;
  alphaContext = { symbol: cleanSym, tf: cleanTf };
  notifyPrefListeners();
}

export function registerAlphaQuoteReader(reader: (() => AlphaQuoteSnapshot) | null): void {
  alphaQuoteReader = reader;
}

export function getAlphaQuoteSnapshot(): AlphaQuoteSnapshot | null {
  return alphaQuoteReader ? alphaQuoteReader() : null;
}

export function resolveActiveQuote(
  symbol: string | null | undefined,
  ticks: Record<string, { last?: string; pct24h?: number | null; receivedAtMs?: number }> | undefined,
  monRows: Array<{ symbol: string; last?: string; pct24h?: number | null; receivedAtMs?: number }> | undefined,
  getDailyPct: (sym: string, price: string | number | undefined) => number | null,
): { price?: string; pct24h: number | null } {
  if (!symbol) return { pct24h: null };
  const t = ticks?.[symbol] ?? ticks?.[symbol.toUpperCase()];
  const monRow = monRows?.find((r) => r.symbol === symbol);
  const price =
    t?.last && (!monRow?.receivedAtMs || (t.receivedAtMs ?? 0) >= monRow.receivedAtMs)
      ? t.last
      : (monRow?.last ?? t?.last);
  const pct24h = price ? (getDailyPct(symbol, price) ?? t?.pct24h ?? monRow?.pct24h ?? null) : (t?.pct24h ?? monRow?.pct24h ?? null);
  return { price, pct24h };
}

export function formatPresenceTimeframe(tf?: string | null): string | null {
  if (!tf) return null;
  const key = tf.trim().toLowerCase();
  if (!key) return null;
  const map: Record<string, string> = {
    "1": "1M",
    "1m": "1M",
    "5": "5M",
    "5m": "5M",
    "15": "15M",
    "15m": "15M",
    "30": "30M",
    "30m": "30M",
    "60": "1H",
    "1h": "1H",
    "240": "4H",
    "4h": "4H",
    "d": "1D",
    "1d": "1D",
    "w": "1W",
    "1w": "1W",
  };
  return map[key] ?? tf.trim().toUpperCase();
}

export function formatPresenceSymbol(symbol?: string | null): string | null {
  const clean = symbol?.trim();
  if (!clean) return null;
  const { base, market } = splitSymbolLabel(clean);
  const label = market ? `${base} ${market}` : base;
  return label.trim() || clean;
}

export function resolvePresenceSmallIcon(symbol?: string | null): string | null {
  const clean = symbol?.trim();
  if (!clean) return null;
  const base = splitSymbolLabel(clean).base.toUpperCase().replace(/[^A-Z0-9]/g, "");
  if (!base) return null;

  if (CRYPTO_PNG_ICONS.has(base)) {
    return `https://cdn.jsdelivr.net/gh/nvstly/icons@main/crypto_icons/${base}.png`;
  }
  if (FOREX_PNG_ICONS.has(base)) {
    return `https://cdn.jsdelivr.net/gh/nvstly/icons@main/forex_icons/${base}.png`;
  }
  if (base.startsWith("XAU")) {
    return "https://cdn.jsdelivr.net/gh/nvstly/icons@main/forex_icons/XAU.png";
  }
  if (base.startsWith("XAG")) {
    return "https://cdn.jsdelivr.net/gh/nvstly/icons@main/forex_icons/XAG.png";
  }
  if (base.length === 6 && FOREX_PNG_ICONS.has(base.slice(0, 3))) {
    return `https://cdn.jsdelivr.net/gh/nvstly/icons@main/forex_icons/${base.slice(0, 3)}.png`;
  }
  if (EQUITY_PNG_ICONS.has(base)) {
    return `https://cdn.jsdelivr.net/gh/nvstly/icons@main/ticker_icons/${base}.png`;
  }
  return null;
}

export function formatPresencePrice(
  symbol: string | null | undefined,
  price: number | string | null | undefined,
): string | null {
  if (price == null || price === "") return null;
  const n = Number(price);
  if (!Number.isFinite(n) || n <= 0) return null;
  const formatted = px(price);
  if (formatted === "—") return null;

  const raw = (symbol ?? "").trim().toUpperCase().replace(/^FH_/, "");
  const base = splitSymbolLabel(raw).base.toUpperCase();
  const isUsdPriced =
    raw.includes("_PERP") ||
    raw.includes("_SPOT") ||
    raw.endsWith("USDT") ||
    raw.endsWith("USDC") ||
    raw === "BTCUSD" ||
    raw === "ETHUSD" ||
    base.startsWith("XAU") ||
    base.startsWith("XAG") ||
    EQUITY_PNG_ICONS.has(base);

  return isUsdPriced ? `$${formatted}` : formatted;
}

export function formatPresenceChange(pct: number | null | undefined): string | null {
  if (typeof pct !== "number" || !Number.isFinite(pct)) return null;
  const sign = pct > 0 ? "+" : pct < 0 ? "-" : "";
  return `${sign}${Math.abs(pct).toFixed(2)}%`;
}

export function formatDiscordPresence(input: {
  view: string;
  symbol?: string | null;
  tf?: string | null;
  price?: number | string | null;
  pct24h?: number | null;
  live?: boolean;
  hideSymbol?: boolean;
}): { details: string; state?: string; smallImage?: string; smallText?: string } {
  const symLabel = formatPresenceSymbol(input.symbol);
  const tfLabel = formatPresenceTimeframe(input.tf);
  const showSymbol = !input.hideSymbol && Boolean(symLabel);

  const priceStr = showSymbol ? formatPresencePrice(input.symbol, input.price) : null;
  const chgStr = showSymbol ? formatPresenceChange(input.pct24h) : null;
  const quotePart = priceStr && chgStr ? `${priceStr} (${chgStr})` : priceStr;

  const smallImage = showSymbol ? (resolvePresenceSmallIcon(input.symbol) ?? undefined) : undefined;
  const smallText =
    showSymbol && smallImage
      ? `${symLabel} · ${input.live === false ? "Offline" : "LIVE"}`
      : undefined;

  switch (input.view) {
    case "mon":
      return showSymbol
        ? {
            details: tfLabel ? `${symLabel} · ${tfLabel}` : (symLabel as string),
            state: quotePart ? `${quotePart} · Monitor` : "Monitor",
            ...(smallImage ? { smallImage, smallText } : {}),
          }
        : { details: "Monitor" };
    case "eval":
      return showSymbol
        ? {
            details: tfLabel ? `${symLabel} · ${tfLabel}` : (symLabel as string),
            state: quotePart ? `${quotePart} · Alpha` : "Alpha",
            ...(smallImage ? { smallImage, smallText } : {}),
          }
        : { details: "Alpha" };
    case "heatmap":
      return { details: "Heatmap" };
    case "macromaps":
      return { details: "Map" };
    case "news":
      return { details: "News" };
    case "research":
      return showSymbol
        ? {
            details: symLabel as string,
            state: quotePart ? `${quotePart} · Research` : "Research",
            ...(smallImage ? { smallImage, smallText } : {}),
          }
        : { details: "Research" };
    case "trades":
      return { details: "Trades" };
    case "log":
    case "settings":
    case "valid":
    default:
      return { details: "Idle" };
  }
}

export async function getDiscordRpcStatus(): Promise<DiscordRpcStatus | null> {
  if (typeof window === "undefined" || !(window as any).__TAURI_INTERNALS__) return null;
  try {
    const status = await invoke<DiscordRpcStatus>("discord_rpc_status");
    if (status) notifyStatusListeners(status);
    return status;
  } catch {
    return null;
  }
}

export async function syncDiscordPresence(
  input: {
    view: string;
    symbol?: string | null;
    tf?: string | null;
    price?: number | string | null;
    pct24h?: number | string | null;
    live?: boolean;
  },
  force = false,
): Promise<DiscordRpcStatus | null> {
  const prefs = getDiscordRpcPrefs();
  const useAlpha = input.view === "eval";
  const effectiveSymbol = useAlpha ? (alphaContext.symbol ?? input.symbol) : input.symbol;
  const effectiveTf = useAlpha ? (alphaContext.tf ?? input.tf) : input.tf;

  const alphaQuote = useAlpha && alphaQuoteReader ? alphaQuoteReader() : null;
  const rawPrice = alphaQuote?.price ?? input.price ?? null;
  const rawPct = alphaQuote?.pct24h ?? input.pct24h ?? null;
  const parsedPct =
    typeof rawPct === "number" && Number.isFinite(rawPct)
      ? rawPct
      : rawPct != null && Number.isFinite(Number(rawPct))
        ? Number(rawPct)
        : null;
  const effectiveLive = alphaQuote?.live ?? input.live;

  const formatted = prefs.enabled
    ? formatDiscordPresence({
        view: input.view,
        symbol: effectiveSymbol,
        tf: effectiveTf,
        price: rawPrice,
        pct24h: parsedPct,
        live: effectiveLive,
        hideSymbol: prefs.hideSymbol,
      })
    : null;

  const payload = {
    enabled: prefs.enabled,
    details: formatted ? formatted.details : null,
    state: formatted?.state ?? null,
    smallImage: formatted?.smallImage ?? null,
    smallText: formatted?.smallText ?? null,
    force,
  };

  const syncKey = [
    payload.enabled,
    payload.details ?? "",
    payload.state ?? "",
    payload.smallImage ?? "",
    payload.smallText ?? "",
  ].join("|");
  if (!force && syncKey === lastSyncKey) {
    return lastStatus;
  }
  lastSyncKey = syncKey;

  if (typeof window === "undefined" || !(window as any).__TAURI_INTERNALS__) {
    return null;
  }

  try {
    const status = await invoke<DiscordRpcStatus>("discord_rpc_update", { payload });
    if (status) notifyStatusListeners(status);
    return status;
  } catch {
    return null;
  }
}
