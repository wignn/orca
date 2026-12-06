import { invoke } from "@tauri-apps/api/core";

export interface NativeMarketTick {
  s: string;
  p: number;
  t: number;
  v: number;
  d: number;
  bid?: number;
  ask?: number;
  vol24?: number;
  chg24?: number;
  hi24?: number;
  lo24?: number;
  src?: string;
  vbasis?: string;
  recv?: string;
  live?: boolean;
}

export interface NativeRealtimeStatus {
  connected?: boolean;
  status?: string;
  error?: string | null;
}

export interface RealtimePollResponse {
  cursor: number;
  status: NativeRealtimeStatus;
  ticks: NativeMarketTick[];
  activeTicks: any[];
  orderbook?: any | null;
  otherEvents: any[];
}

export type RealtimeBatchListener = (batch: RealtimePollResponse) => void;

const listeners = new Set<RealtimeBatchListener>();
let loopCounter = 0;
let activeLoopGen = 0;
let cursor = 0;
let lastStatus: NativeRealtimeStatus | null = null;
let lastErrorMsg = "";

async function runPollLoop(gen: number): Promise<void> {
  let errorStreak = 0;

  try {
    while (activeLoopGen === gen && listeners.size > 0) {
      try {
        const batch = await invoke<RealtimePollResponse>("pia_poll_realtime_batch", {
          since: cursor,
        });
        if (activeLoopGen !== gen || listeners.size === 0) break;
        errorStreak = 0;

        if (batch && typeof batch.cursor === "number") {
          cursor = batch.cursor;
          if (batch.status) lastStatus = batch.status;

          const hasPayload =
            batch.ticks.length > 0 ||
            batch.activeTicks.length > 0 ||
            batch.orderbook != null ||
            batch.otherEvents.length > 0 ||
            Boolean(batch.status);

          if (hasPayload) {
            for (const listener of listeners) {
              try {
                listener(batch);
              } catch (err) {
                console.warn("[native-realtime] Listener error:", err);
              }
            }
          }
        }
      } catch (err) {
        if (activeLoopGen !== gen || listeners.size === 0) break;
        errorStreak += 1;
        const msg = err instanceof Error ? err.message : String(err);
        if (msg !== lastErrorMsg) {
          lastErrorMsg = msg;
          console.warn("[native-realtime] Poll error:", msg);
        }
        const backoffMs = Math.min(2000, 300 * errorStreak);
        await new Promise((resolve) => setTimeout(resolve, backoffMs));
        if (activeLoopGen !== gen || listeners.size === 0) break;
      }
    }
  } finally {
    if (activeLoopGen === gen) {
      activeLoopGen = 0;
    }
  }
}

/**
 * Subscribe to Rust's coalesced zero-ExecuteScript realtime stream.
 * All callers inside the same window share one HTTP/fetch IPC long-poll loop.
 */
export function subscribeNativeRealtime(listener: RealtimeBatchListener): () => void {
  listeners.add(listener);
  if (lastStatus) {
    try {
      listener({
        cursor,
        status: lastStatus,
        ticks: [],
        activeTicks: [],
        orderbook: null,
        otherEvents: [],
      });
    } catch (err) {
      console.warn("[native-realtime] Initial status notify error:", err);
    }
  }
  if (activeLoopGen === 0) {
    const gen = ++loopCounter;
    activeLoopGen = gen;
    void runPollLoop(gen);
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      activeLoopGen = 0;
      cursor = 0;
    }
  };
}

const hot = (import.meta as any).hot;
if (hot) {
  hot.dispose(() => {
    activeLoopGen = 0;
    cursor = 0;
    listeners.clear();
  });
}
