import { expect, test } from "bun:test";
import { short, splitSymbolLabel } from "../src/lib/format";

test("splitSymbolLabel extracts base and PERP/SPOT market badges", () => {
  expect(splitSymbolLabel("BTCUSDT_PERP")).toEqual({ base: "BTC", market: "PERP" });
  expect(splitSymbolLabel("BTCUSDT_SPOT")).toEqual({ base: "BTC", market: "SPOT" });
  expect(splitSymbolLabel("ETHUSDT_PERP")).toEqual({ base: "ETH", market: "PERP" });
  expect(splitSymbolLabel("ETHUSDT_SPOT")).toEqual({ base: "ETH", market: "SPOT" });
  expect(splitSymbolLabel("SOLUSDT_PERP")).toEqual({ base: "SOL", market: "PERP" });
  expect(splitSymbolLabel("SOLUSDT_SPOT")).toEqual({ base: "SOL", market: "SPOT" });
  expect(splitSymbolLabel("XRPUSDT_PERP")).toEqual({ base: "XRP", market: "PERP" });
  expect(splitSymbolLabel("XRPUSDT_SPOT")).toEqual({ base: "XRP", market: "SPOT" });
  expect(splitSymbolLabel("btcusdt_perp")).toEqual({ base: "btcusdt".replace(/usdt$/i, ""), market: "PERP" });
  expect(splitSymbolLabel("USDT_SPOT")).toEqual({ base: "USDT", market: "SPOT" });
});

test("splitSymbolLabel preserves regular crypto, FX, metals, and index symbols", () => {
  expect(splitSymbolLabel("BTCUSDT")).toEqual({ base: "BTC", market: null });
  expect(splitSymbolLabel("XAUUSD")).toEqual({ base: "XAU", market: null });
  expect(splitSymbolLabel("FH_NAS100")).toEqual({ base: "NAS100", market: null });
  expect(splitSymbolLabel("EURUSD")).toEqual({ base: "EUR", market: null });
  expect(splitSymbolLabel("USDJPY")).toEqual({ base: "USDJPY", market: null });
  expect(splitSymbolLabel("GBPMXNM")).toEqual({ base: "GBPMXNM", market: null });
});

test("short preserves PERP and SPOT markers alongside base symbol", () => {
  expect(short("BTCUSDT_PERP")).toBe("BTC PERP");
  expect(short("BTCUSDT_SPOT")).toBe("BTC SPOT");
  expect(short("SOLUSDT_PERP")).toBe("SOL PERP");
  expect(short("XRPUSDT_SPOT")).toBe("XRP SPOT");
  expect(short("BTCUSDT")).toBe("BTC");
  expect(short("XAUUSD")).toBe("XAU");
  expect(short("FH_NAS100")).toBe("NAS100");
});
