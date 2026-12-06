import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  DISCORD_RPC_PREFS_KEY,
  formatDiscordPresence,
  formatPresenceChange,
  formatPresencePrice,
  formatPresenceSymbol,
  formatPresenceTimeframe,
  getDiscordRpcPrefs,
  resolveActiveQuote,
  resolvePresenceSmallIcon,
  setDiscordRpcPrefs,
} from "../src/lib/discord-rpc";

const originalLocalStorage = globalThis.localStorage;

function createMockStorage() {
  const store = new Map<string, string>();
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, val: string) => {
      store.set(key, String(val));
    },
    removeItem: (key: string) => {
      store.delete(key);
    },
    clear: () => store.clear(),
  } as unknown as Storage;
}

beforeEach(() => {
  (globalThis as any).localStorage = createMockStorage();
});

afterEach(() => {
  (globalThis as any).localStorage = originalLocalStorage;
});

test("formatPresenceTimeframe normalizes monitor and Alpha timeframes", () => {
  expect(formatPresenceTimeframe("1")).toBe("1M");
  expect(formatPresenceTimeframe("5")).toBe("5M");
  expect(formatPresenceTimeframe("15")).toBe("15M");
  expect(formatPresenceTimeframe("60")).toBe("1H");
  expect(formatPresenceTimeframe("240")).toBe("4H");
  expect(formatPresenceTimeframe("D")).toBe("1D");
  expect(formatPresenceTimeframe("1m")).toBe("1M");
  expect(formatPresenceTimeframe("4h")).toBe("4H");
  expect(formatPresenceTimeframe("1D")).toBe("1D");
  expect(formatPresenceTimeframe(null)).toBeNull();
});

test("formatPresenceSymbol formats perpetual, spot, and plain tickers concisely", () => {
  expect(formatPresenceSymbol("BTCUSDT_PERP")).toBe("BTC PERP");
  expect(formatPresenceSymbol("ETHUSDT_SPOT")).toBe("ETH SPOT");
  expect(formatPresenceSymbol("XAUUSD")).toBe("XAU");
  expect(formatPresenceSymbol("FH_NAS100")).toBe("NAS100");
  expect(formatPresenceSymbol("")).toBeNull();
});

test("formatPresencePrice and formatPresenceChange handle crypto, metals, equities, and forex cleanly", () => {
  expect(formatPresencePrice("BTCUSDT_SPOT", "43494.46")).toBe("$43,494.46");
  expect(formatPresencePrice("XAUUSD", 3794.1)).toBe("$3,794.10");
  expect(formatPresencePrice("NVDA", 142.5)).toBe("$142.50");
  expect(formatPresencePrice("EURUSD", "1.082905")).toBe("1.082905");
  expect(formatPresencePrice("USDJPY", "160.6915")).toBe("160.6915");
  expect(formatPresencePrice("FH_NAS100", 26887.15)).toBe("26,887.15");
  expect(formatPresencePrice("BTCUSDT_SPOT", null)).toBeNull();
  expect(formatPresencePrice("BTCUSDT_SPOT", 0)).toBeNull();

  expect(formatPresenceChange(2.45)).toBe("+2.45%");
  expect(formatPresenceChange(-0.4)).toBe("-0.40%");
  expect(formatPresenceChange(0)).toBe("0.00%");
  expect(formatPresenceChange(null)).toBeNull();
});

test("resolvePresenceSmallIcon resolves verified PNG URLs and omits unverified tickers", () => {
  expect(resolvePresenceSmallIcon("BTCUSDT_SPOT")).toBe(
    "https://cdn.jsdelivr.net/gh/nvstly/icons@main/crypto_icons/BTC.png",
  );
  expect(resolvePresenceSmallIcon("XAUUSD")).toBe(
    "https://cdn.jsdelivr.net/gh/nvstly/icons@main/forex_icons/XAU.png",
  );
  expect(resolvePresenceSmallIcon("USDJPY")).toBe(
    "https://cdn.jsdelivr.net/gh/nvstly/icons@main/forex_icons/USD.png",
  );
  expect(resolvePresenceSmallIcon("NVDA")).toBe(
    "https://cdn.jsdelivr.net/gh/nvstly/icons@main/ticker_icons/NVDA.png",
  );
  expect(resolvePresenceSmallIcon("FH_NAS100")).toBeNull();
  expect(resolvePresenceSmallIcon("UNKNOWN_CUSTOM")).toBeNull();
});

test("formatDiscordPresence formats rich quotes, corner badge, and Map workspace", () => {
  expect(
    formatDiscordPresence({
      view: "mon",
      symbol: "BTCUSDT_SPOT",
      tf: "60",
      price: "43494.46",
      pct24h: -0.4,
      live: true,
      hideSymbol: false,
    }),
  ).toEqual({
    details: "BTC SPOT · 1H",
    state: "$43,494.46 (-0.40%) · Monitor",
    smallImage: "https://cdn.jsdelivr.net/gh/nvstly/icons@main/crypto_icons/BTC.png",
    smallText: "BTC SPOT · LIVE",
  });

  expect(
    formatDiscordPresence({
      view: "eval",
      symbol: "SOLUSDT_PERP",
      tf: "1h",
      price: "58.23",
      pct24h: 1.78,
      live: false,
      hideSymbol: false,
    }),
  ).toEqual({
    details: "SOL PERP · 1H",
    state: "$58.23 (+1.78%) · Alpha",
    smallImage: "https://cdn.jsdelivr.net/gh/nvstly/icons@main/crypto_icons/SOL.png",
    smallText: "SOL PERP · Offline",
  });

  expect(formatDiscordPresence({ view: "heatmap", symbol: "BTCUSDT_PERP", tf: "5" })).toEqual({
    details: "Heatmap",
  });
  expect(formatDiscordPresence({ view: "macromaps", symbol: "BTCUSDT_PERP", tf: "5" })).toEqual({
    details: "Map",
  });
  expect(formatDiscordPresence({ view: "news" })).toEqual({ details: "News" });
  expect(
    formatDiscordPresence({
      view: "research",
      symbol: "XAUUSD",
      price: "3794.10",
      pct24h: 0,
      live: true,
      hideSymbol: false,
    }),
  ).toEqual({
    details: "XAU",
    state: "$3,794.10 (0.00%) · Research",
    smallImage: "https://cdn.jsdelivr.net/gh/nvstly/icons@main/forex_icons/XAU.png",
    smallText: "XAU · LIVE",
  });
  expect(formatDiscordPresence({ view: "trades" })).toEqual({ details: "Trades" });
  expect(formatDiscordPresence({ view: "log" })).toEqual({ details: "Idle" });
  expect(formatDiscordPresence({ view: "settings" })).toEqual({ details: "Idle" });
});

test("formatDiscordPresence hides symbol, price, and corner icon under hideSymbol mode", () => {
  expect(
    formatDiscordPresence({
      view: "mon",
      symbol: "BTCUSDT_PERP",
      tf: "5",
      price: "43500",
      pct24h: 1.2,
      hideSymbol: true,
    }),
  ).toEqual({ details: "Monitor" });
  expect(
    formatDiscordPresence({
      view: "eval",
      symbol: "BTCUSDT_PERP",
      tf: "5",
      price: "43500",
      pct24h: 1.2,
      hideSymbol: true,
    }),
  ).toEqual({ details: "Alpha" });
  expect(
    formatDiscordPresence({
      view: "research",
      symbol: "BTCUSDT_PERP",
      price: "43500",
      pct24h: 1.2,
      hideSymbol: true,
    }),
  ).toEqual({ details: "Research" });
  expect(formatDiscordPresence({ view: "mon", symbol: null, tf: "5", hideSymbol: false })).toEqual({
    details: "Monitor",
  });
});

test("resolveActiveQuote picks newer timestamp between tick and monitor snapshot", () => {
  const fromTick = resolveActiveQuote(
    "BTCUSDT_SPOT",
    { BTCUSDT_SPOT: { last: "43510.00", pct24h: 0.5, receivedAtMs: 2000 } },
    [{ symbol: "BTCUSDT_SPOT", last: "43490.00", pct24h: 0.1, receivedAtMs: 1000 }],
    () => 0.42,
  );
  expect(fromTick).toEqual({ price: "43510.00", pct24h: 0.42 });

  const fromMonitor = resolveActiveQuote(
    "BTCUSDT_SPOT",
    { BTCUSDT_SPOT: { last: "43400.00", pct24h: -0.2, receivedAtMs: 1000 } },
    [{ symbol: "BTCUSDT_SPOT", last: "43550.00", pct24h: 0.9, receivedAtMs: 3000 }],
    () => null,
  );
  expect(fromMonitor).toEqual({ price: "43550.00", pct24h: -0.2 });
});

test("getDiscordRpcPrefs and setDiscordRpcPrefs persist preferences", () => {
  expect(getDiscordRpcPrefs()).toEqual({ enabled: true, hideSymbol: false });
  const updated = setDiscordRpcPrefs({ hideSymbol: true });
  expect(updated).toEqual({ enabled: true, hideSymbol: true });
  expect(getDiscordRpcPrefs()).toEqual({ enabled: true, hideSymbol: true });

  const disabled = setDiscordRpcPrefs({ enabled: false });
  expect(disabled).toEqual({ enabled: false, hideSymbol: true });
  expect(JSON.parse(globalThis.localStorage.getItem(DISCORD_RPC_PREFS_KEY) || "{}")).toEqual({
    enabled: false,
    hideSymbol: true,
  });
});
