import { expect, test } from "bun:test";
import { computeBaselineClose, dailyChange, setDayClose } from "../src/lib/daily-change";
import { getMarketSessionStatus, getUniverseSessionStatus } from "../src/alpha/utils/market-session";

test("computeBaselineClose uses Previous Trading Session Close (TradingView standard), not today's Open", () => {
  // Friday trading day: closes at 100 (21:00 UTC = 16:00 ET in EST)
  const fridayCloseMs = Date.parse("2026-11-27T21:00:00Z");
  // Monday trading day: opens with a gap up at 110, currently at 112 (14:30 UTC = 09:30 ET)
  const mondayOpenMs = Date.parse("2026-11-30T14:30:00Z");
  const mondayCurMs = Date.parse("2026-11-30T15:30:00Z");

  const candles = [
    { time: fridayCloseMs, close: 100, open: 98 },
    { time: mondayOpenMs, close: 111, open: 110 },
    { time: mondayCurMs, close: 112, open: 111 }
  ];

  const baseline = computeBaselineClose(candles, mondayCurMs, "NVDA");

  // Must pick Friday's official close (100), NOT Monday's open (110)
  expect(baseline).toBe(100);

  // Calculate change for 112 current price
  setDayClose("TEST_STOCK", baseline!);
  const pct = dailyChange("TEST_STOCK", 112);

  // +12.00% ((112 - 100) / 100 * 100), capturing the overnight gap
  expect(pct).toBeCloseTo(12.0, 2);
});

test("computeBaselineClose handles IDX Indonesian stocks 16:00 WIB daily boundary", () => {
  // Friday IDX session closes at 16:00 WIB = 09:00 UTC
  const fridayIdxCloseMs = Date.parse("2026-11-27T09:00:00Z");
  // Monday IDX session opens at 09:00 WIB = 02:00 UTC, currently at 10:00 WIB = 03:00 UTC
  const mondayIdxMs = Date.parse("2026-11-30T03:00:00Z");

  const candles = [
    { time: fridayIdxCloseMs, close: 9800, open: 9750 },
    { time: mondayIdxMs, close: 10100, open: 9900 }
  ];

  const baseline = computeBaselineClose(candles, mondayIdxMs, "BBCA");
  expect(baseline).toBe(9800);

  setDayClose("BBCA", baseline!);
  const pct = dailyChange("BBCA", 10100);
  expect(pct).toBeCloseTo(3.06, 2);
});

test("computeBaselineClose handles crypto UTC 00:00 daily boundary", () => {
  // Yesterday UTC 23:00 candle close (which is 00:00 UTC day close)
  const yesterdayCloseMs = Date.parse("2026-11-29T23:00:00Z");
  // Today UTC 01:00 candle
  const todayMs = Date.parse("2026-11-30T01:00:00Z");

  const candles = [
    { time: yesterdayCloseMs, close: 90000, open: 89500 },
    { time: todayMs, close: 92700, open: 90000 }
  ];

  const baseline = computeBaselineClose(candles, todayMs, "BTCUSDT");
  expect(baseline).toBe(90000);

  setDayClose("BTC_TEST", baseline!);
  const pct = dailyChange("BTC_TEST", 92700);

  // +3.00% ((92700 - 90000) / 90000 * 100)
  expect(pct).toBeCloseTo(3.0, 2);
});

test("getMarketSessionStatus accurately tracks session open and close states", () => {
  // Crypto is always open (24/7)
  const cryptoStatus = getMarketSessionStatus("crypto", "BTCUSDT");
  expect(cryptoStatus.isOpen).toBe(true);
  expect(cryptoStatus.is24_7).toBe(true);

  // US Equities Monday at 14:00 ET (Regular hours)
  const usOpenDate = new Date("2026-11-30T19:00:00Z"); // 14:00 ET in November (EST UTC-5)
  const usStatus = getMarketSessionStatus("stocks_us", "NVDA", usOpenDate);
  expect(usStatus.isOpen).toBe(true);
  expect(usStatus.status).toBe("open");

  // US Equities Sunday (Weekend Closed)
  const usWeekendDate = new Date("2026-11-29T19:00:00Z");
  const usWeekendStatus = getMarketSessionStatus("stocks_us", "NVDA", usWeekendDate);
  expect(usWeekendStatus.isOpen).toBe(false);
  expect(usWeekendStatus.status).toBe("closed");

  // IDX Monday at 10:00 WIB (Session 1 Open) -> 03:00 UTC
  const idxOpenDate = new Date("2026-11-30T03:00:00Z");
  const idxStatus = getMarketSessionStatus("stocks_idx", "BBCA", idxOpenDate);
  expect(idxStatus.isOpen).toBe(true);
  expect(idxStatus.status).toBe("open");

  // Universe selector helper
  const universeStatus = getUniverseSessionStatus("crypto");
  expect(universeStatus.isOpen).toBe(true);
});

test("computeBaselineClose falls back safely to rolling 24h or session open if no previous calendar day in range", () => {
  const now = Date.parse("2026-11-30T12:00:00Z");
  const candlesWithinSameDay = [
    { time: now - 3600000 * 2, open: 50, close: 52 },
    { time: now - 3600000, open: 52, close: 54 }
  ];

  const baseline = computeBaselineClose(candlesWithinSameDay, now);
  // Uses earliest open
  expect(baseline).toBe(50);
});

test("dailyChange returns null on invalid or non-finite inputs", () => {
  expect(dailyChange("NONEXISTENT", 100)).toBeNull();
  expect(dailyChange("TEST_STOCK", null)).toBeNull();
  expect(dailyChange("TEST_STOCK", NaN)).toBeNull();
  expect(dailyChange("TEST_STOCK", 0)).toBeNull();
});
