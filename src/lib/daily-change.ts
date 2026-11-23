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

function notify() { listeners.forEach((listener) => listener()); }

async function fetchClose(symbol: string): Promise<void> {
  try {
    const response: any = await invoke("pia_get_candles", { symbol, timeframe: "60", limit: 48 });
    const rows = response?.items ?? response?.data?.items;
    if (!Array.isArray(rows)) throw new Error("Invalid candle response");
    const target = Date.now() - DAY_MS;
    const candle = rows.map((row: any) => {
      const rawTime = Number(row.time);
      return { time: rawTime < 1e12 ? rawTime * 1000 : rawTime, close: Number(row.close) };
    }).filter((row: { time: number; close: number }) =>
      Number.isFinite(row.time) && row.time <= target && target - row.time <= 3 * 3_600_000 &&
      Number.isFinite(row.close) && row.close > 0
    ).sort((a: { time: number }, b: { time: number }) => b.time - a.time)[0];
    cache.set(symbol, { close: candle?.close ?? null, fetchedAt: Date.now() });
  } catch {
    cache.set(symbol, { close: null, fetchedAt: Date.now() - TTL_MS + RETRY_MS });
  } finally {
    notify();
  }
}

function drain() {
  while (active < 4 && queue.length) {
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

function request(symbols: string[]) {
  const now = Date.now();
  for (const symbol of symbols) {
    const entry = cache.get(symbol);
    if (!symbol || pending.has(symbol) || queue.includes(symbol) || (entry && now - entry.fetchedAt < TTL_MS)) continue;
    queue.push(symbol);
  }
  drain();
}

export function dailyChange(symbol: string, price: unknown): number | null {
  const close = cache.get(symbol)?.close;
  const current = Number(price);
  return close != null && close > 0 && price != null && Number.isFinite(current) && current > 0
    ? ((current - close) / close) * 100 : null;
}

export function useDailyChanges(symbols: string[]): void {
  const [, update] = useState(0);
  const key = [...new Set(symbols)].sort().join(",");
  useEffect(() => {
    const listener = () => update((value) => value + 1);
    listeners.add(listener);
    const selected = key ? key.split(",") : [];
    request(selected);
    const timer = setInterval(() => { if (!document.hidden) request(selected); }, TTL_MS);
    return () => { listeners.delete(listener); clearInterval(timer); };
  }, [key]);
}
