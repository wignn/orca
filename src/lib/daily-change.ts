import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

const DAY_MS = 86_400_000;
const TTL_MS = 15 * 60_000;
const RETRY_MS = 60_000;
const cache = new Map<string, { close: number | null; fetchedAt: number }>();
const pending = new Map<string, Promise<void>>();
const listeners = new Set<() => void>();
const queue: string[] = [];
let active = 0;

function notify() {
  listeners.forEach((listener) => listener());
}

async function fetchClose(symbol: string): Promise<void> {
  const clean = symbol.trim().toUpperCase();
  try {
    const isTauri = typeof window !== "undefined" && Boolean((window as any).__TAURI_INTERNALS__);
    if (!isTauri) {
      cache.set(clean, { close: null, fetchedAt: Date.now() - TTL_MS + RETRY_MS });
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

    const target = Date.now() - DAY_MS;
    // 1. Candles before or at target (~24h ago): pick the latest one closest to target
    const pastCandles = parsed.filter((r) => r.time <= target);
    let baselineClose: number;
    if (pastCandles.length > 0) {
      baselineClose = pastCandles[pastCandles.length - 1].close;
    } else {
      // 2. All candles are within last 24h: earliest open/close is the 24h baseline
      baselineClose = parsed[0].open > 0 ? parsed[0].open : parsed[0].close;
    }

    cache.set(clean, { close: baselineClose, fetchedAt: Date.now() });
  } catch {
    cache.set(clean, { close: null, fetchedAt: Date.now() - TTL_MS + RETRY_MS });
  } finally {
    notify();
  }
}

function drain() {
  while (active < 12 && queue.length) {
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
    if (!sym) continue;
    const clean = sym.trim().toUpperCase();
    const entry = cache.get(clean);
    if (pending.has(clean) || queue.includes(clean) || (entry && now - entry.fetchedAt < TTL_MS)) continue;
    queue.push(clean);
  }
  drain();
}

export function getDayClose(symbol: string): number | null {
  const clean = symbol.trim().toUpperCase();
  return cache.get(clean)?.close ?? null;
}

export function setDayClose(symbol: string, close: number): void {
  const clean = symbol.trim().toUpperCase();
  if (Number.isFinite(close) && close > 0) {
    cache.set(clean, { close, fetchedAt: Date.now() });
    notify();
  }
}

export function dailyChange(symbol: string, price: unknown): number | null {
  const clean = symbol.trim().toUpperCase();
  const entry = cache.get(clean);
  const close = entry?.close;
  const current = Number(price);

  if (!entry && !pending.has(clean)) {
    request([clean]);
  }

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
