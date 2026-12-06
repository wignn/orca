import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, useSyncExternalStore } from "react";
import { getMarketSessionParams } from "../alpha/utils/market-session";
import { lruGet, lruSet } from "./lru";

const DAY_MS = 86_400_000;
const TTL_MS = 15 * 60_000;
const RETRY_MS = 5 * 60_000;
const MAX_CONCURRENT = 2;
const MAX_QUEUE = 80;
const MAX_CACHE_SYMBOLS = 500;
const cache = new Map<string, { close: number | null; closes: number[]; fetchedAt: number }>();
const pending = new Map<string, Promise<void>>();
const listeners = new Set<() => void>();
const queue: string[] = [];
let active = 0;
let pausedCount = 0;
let cacheRevision = 0;

function notify() {
  cacheRevision++;
  listeners.forEach((listener) => listener());
}

/** Observe already-requested history without adding requests or extending its TTL. */
export function useDailyChangeCache(): void {
  useSyncExternalStore((listener) => {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  }, () => cacheRevision, () => 0);
}

export function pauseDailyChange(paused: boolean): void {
  pausedCount = Math.max(0, pausedCount + (paused ? 1 : -1));
  if (pausedCount === 0) drain();
}

function getSessionDayKey(timeMs: number, timeZone: string, sessionCloseHour: number): string {
  try {
    const parts = new Intl.DateTimeFormat("en-US", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "numeric",
      minute: "numeric",
      hour12: false
    }).formatToParts(new Date(timeMs));

    let year = "";
    let month = "";
    let day = "";
    let hour = 0;
    let minute = 0;
    for (const p of parts) {
      if (p.type === "year") year = p.value;
      else if (p.type === "month") month = p.value;
      else if (p.type === "day") day = p.value;
      else if (p.type === "hour") hour = parseInt(p.value, 10);
      else if (p.type === "minute") minute = parseInt(p.value, 10);
    }

    const minutesFromMidnight = hour * 60 + minute;
    const sessionCloseMinutes = Math.floor(sessionCloseHour * 60);

    // If candle closed strictly after the official session close (e.g. after-hours),
    // it belongs to the next session cycle.
    if (sessionCloseHour < 24 && minutesFromMidnight > sessionCloseMinutes) {
      const nextMs = timeMs + 12 * 3600 * 1000;
      const nextParts = new Intl.DateTimeFormat("en-US", {
        timeZone,
        year: "numeric",
        month: "2-digit",
        day: "2-digit"
      }).formatToParts(new Date(nextMs));
      for (const p of nextParts) {
        if (p.type === "year") year = p.value;
        else if (p.type === "month") month = p.value;
        else if (p.type === "day") day = p.value;
      }
    }

    return `${year}-${month}-${day}`;
  } catch {
    return new Date(timeMs).toISOString().slice(0, 10);
  }
}

/**
 * Computes the official baseline price following TradingView and exchange standards:
 * - Uses Previous Trading Day Close (last candle of the prior trading day / UTC 00:00 close for crypto).
 * - Timezone-aware session alignment: US Equities (16:00 ET close), IDX (16:00 WIB close), Forex (17:00 ET close).
 * - NOT from today's Open (so overnight gap-ups/gap-downs are correctly reflected in Change %).
 * - Falls back to rolling 24-hour target or session open when previous calendar day is not in range.
 */
export function computeBaselineClose(
  candles: Array<{ time: number; close: number; open?: number }>,
  nowMs = Date.now(),
  targetOrOptions?: string | { timeZone?: string; sessionCloseHour?: number }
): number | null {
  if (!candles || candles.length === 0) return null;

  const valid = candles
    .filter((r) => Number.isFinite(r.time) && Number.isFinite(r.close) && r.close > 0)
    .sort((a, b) => a.time - b.time);

  if (valid.length === 0) return null;

  let timeZone = "UTC";
  let sessionCloseHour = 24;

  if (typeof targetOrOptions === "string") {
    const params = getMarketSessionParams(targetOrOptions);
    timeZone = params.timeZone;
    sessionCloseHour = params.sessionCloseHour;
  } else if (targetOrOptions && typeof targetOrOptions === "object") {
    timeZone = targetOrOptions.timeZone || "UTC";
    sessionCloseHour = targetOrOptions.sessionCloseHour ?? 24;
  }

  const latestTime = valid[valid.length - 1].time;
  const latestSessionKey = getSessionDayKey(latestTime, timeZone, sessionCloseHour);

  // 1. Candles that closed on a trading session prior to the latest candle
  const priorDayCandles = valid.filter(
    (r) => getSessionDayKey(r.time, timeZone, sessionCloseHour) < latestSessionKey
  );

  if (priorDayCandles.length > 0) {
    // Previous session close (official baseline for stocks, forex, and UTC daily crypto)
    return priorDayCandles[priorDayCandles.length - 1].close;
  }

  // 2. Fallback for intraday-only data: rolling 24-hour target
  const target = nowMs - DAY_MS;
  const pastCandles = valid.filter((r) => r.time <= target);
  if (pastCandles.length > 0) {
    return pastCandles[pastCandles.length - 1].close;
  }

  // 3. Fallback: session open of the earliest available candle
  const first = valid[0];
  return first.open != null && first.open > 0 ? first.open : first.close;
}

async function fetchClose(symbol: string): Promise<void> {
  const clean = symbol.trim().toUpperCase();
  try {
    const isTauri = typeof window !== "undefined" && Boolean((window as any).__TAURI_INTERNALS__);
    if (!isTauri) {
      lruSet(cache, clean, { close: null, closes: [], fetchedAt: Date.now() - TTL_MS + RETRY_MS }, MAX_CACHE_SYMBOLS);
      return;
    }

    const response: any = await invoke("pia_get_candles", { symbol: clean, timeframe: "60", limit: 48 });
    const rows = response?.items ?? response?.data?.items ?? response?.candles;
    if (!Array.isArray(rows) || rows.length === 0) {
      throw new Error("Invalid or empty candle response");
    }

    const parsed = rows
      .map((row: any) => {
        const rawTime = Number(row.time ?? row.timestamp ?? 0);
        const time = rawTime < 1e12 ? rawTime * 1000 : rawTime;
        const close = Number(row.close);
        const open = Number(row.open ?? row.close);
        return { time, close, open };
      })
      .filter((r) => Number.isFinite(r.time) && Number.isFinite(r.close) && r.close > 0)
      .sort((a, b) => a.time - b.time);

    if (parsed.length === 0) {
      throw new Error("No parsed candles with valid prices");
    }

    const baselineClose = computeBaselineClose(parsed, Date.now(), clean);
    if (baselineClose == null) {
      throw new Error("Could not compute valid baseline close");
    }

    const closes = parsed.slice(-24).map((r) => r.close);
    lruSet(cache, clean, { close: baselineClose, closes, fetchedAt: Date.now() }, MAX_CACHE_SYMBOLS);
  } catch {
    const prev = cache.get(clean);
    lruSet(cache, clean, { close: prev?.close ?? null, closes: prev?.closes ?? [], fetchedAt: Date.now() - TTL_MS + RETRY_MS }, MAX_CACHE_SYMBOLS);
  } finally {
    notify();
  }
}

function drain() {
  if (pausedCount > 0) return;
  while (active < MAX_CONCURRENT && queue.length) {
    const symbol = queue.shift()!;
    active++;
    const task = fetchClose(symbol).finally(() => {
      pending.delete(symbol);
      active--;
      drain();
    });
    pending.set(symbol, task);
  }
}

export function request(symbols: string[]) {
  const now = Date.now();
  for (const sym of symbols) {
    if (!sym || queue.length >= MAX_QUEUE) continue;
    const clean = sym.trim().toUpperCase();
    const entry = cache.get(clean);
    if (pending.has(clean) || queue.includes(clean) || (entry && now - entry.fetchedAt < TTL_MS)) continue;
    queue.push(clean);
  }
  drain();
}

export function getDayClose(symbol: string): number | null {
  const clean = symbol.trim().toUpperCase();
  return lruGet(cache, clean)?.close ?? null;
}

export function getSparkCloses(symbol: string): number[] | null {
  const clean = symbol.trim().toUpperCase();
  const closes = lruGet(cache, clean)?.closes;
  return closes && closes.length > 1 ? closes : null;
}

export function setDayClose(symbol: string, close: number): void {
  const clean = symbol.trim().toUpperCase();
  if (Number.isFinite(close) && close > 0) {
    const prev = cache.get(clean);
    lruSet(cache, clean, { close, closes: prev?.closes ?? [], fetchedAt: Date.now() }, MAX_CACHE_SYMBOLS);
    notify();
  }
}

export function dailyChange(symbol: string, price: unknown): number | null {
  const clean = symbol.trim().toUpperCase();
  const entry = lruGet(cache, clean);
  const close = entry?.close;
  const current = Number(price);

  return close != null && close > 0 && price != null && Number.isFinite(current) && current > 0
    ? ((current - close) / close) * 100
    : null;
}

export function useDailyChanges(symbols: string[]): void {
  const [, update] = useState(0);
  const key = [...new Set(symbols.map((s) => s.trim().toUpperCase()))].sort().join(",");
  useEffect(() => {
    const listener = () => update((value) => value + 1);
    listeners.add(listener);
    const selected = key ? key.split(",") : [];
    request(selected);
    const timer = setInterval(() => {
      if (!document.hidden) request(selected);
    }, TTL_MS);
    return () => {
      listeners.delete(listener);
      clearInterval(timer);
    };
  }, [key]);
}
