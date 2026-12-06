import { useSyncExternalStore } from "react";
import type { NewsHeadline } from "./news-reader";

export type Tick = {
  last?: string;
  mark?: string;
  bid?: string;
  ask?: string;
  testnet_last?: string;
  pct24h?: number | null;
  changeBasis?: string;
  source?: string;
  receivedAtMs?: number;
  sourceTimestampMs?: number;
  ts: number;
};

export type Book = {
  symbol: string;
  bids: [number, number][];
  asks: [number, number][];
  ts: number;
  sourceTimestampMs?: number;
  receivedAtMs?: number;
  venue?: string;
  instrumentId?: string;
  sizeUnit?: string;
  depthType?: string;
  synthetic?: boolean;
  isLive?: boolean;
  unavailableReason?: string;
};

export type Bar = {
  symbol: string;
  tf: string;
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
};

export type TapeEntry =
  | { kind: "trade"; id: string; side: "BUY" | "SELL"; size: number; price: number; time: string }
  | { kind: "quote"; id: string; bid: number | null; ask: number | null; price: number; time: string };

export type AuthProfile = { name: string | null; email: string | null; avatarUrl: string | null };

export type State = {
  ov: any | null;
  auth: { checked: boolean; user: AuthProfile | null };
  mon: any | null;
  mkt: any | null;
  decisions: any[];
  latest: Record<string, any>;
  news: {
    forecasts: any[];
    headlines: NewsHeadline[];
    total: number | null;
    hasMore: boolean;
    loading: boolean;
    loadingMore: boolean;
    query: string;
    source: string;
    sources: string[];
    error: string | null;
  };
  symbol: string | null;
  newsScope: "all" | "symbol";
  inspectorOpen: boolean;
  tf: string;
  view: "mon" | "eval" | "heatmap" | "macromaps" | "news" | "trades" | "log" | "valid" | "settings" | "research";
  ticks: Record<string, Tick>;
  tickHistory: Array<{ price: number; receivedAt: number; count?: number }>;
  tape: TapeEntry[];
  book: Book | null;
  socket: { connected: boolean; lastMsg: number; latencyMs: number | null; msgs: number; error?: string | null };
  modal: { kind: "decision" | "state" | "keys" | "help" | "tf" | "universe" | "strategy" | "news-reader"; data?: any } | null;
  cmdHint: string | null;
  rev: { trades: number; events: number; eval: number };
  credentials: { baseUrl: string; wsUrl: string; apiKey?: string; jwtToken?: string };
};

const DEFAULT_BASE_URL = "https://api-engine.wign.dev";
const DEFAULT_WS_URL = "wss://api-engine.wign.dev/api/v1/ws";

let state: State = {
  ov: null,
  auth: { checked: false, user: null },
  mon: null,
  mkt: null,
  decisions: [],
  latest: {},
  news: {
    forecasts: [],
    headlines: [],
    total: null,
    hasMore: false,
    loading: false,
    loadingMore: false,
    query: "",
    source: "",
    sources: [],
    error: null,
  },
  symbol: null,
  newsScope: "all",
  inspectorOpen: false,
  tf: "5",
  view: "mon",
  ticks: {},
  tickHistory: [],
  tape: [],
  book: null,
  socket: { connected: false, lastMsg: 0, latencyMs: null, msgs: 0, error: null },
  modal: null,
  cmdHint: null,
  rev: { trades: 0, events: 0, eval: 0 },
  credentials: {
    baseUrl: typeof localStorage !== "undefined" ? localStorage.getItem("orca_base_url") || DEFAULT_BASE_URL : DEFAULT_BASE_URL,
    wsUrl: typeof localStorage !== "undefined" ? localStorage.getItem("orca_ws_url") || DEFAULT_WS_URL : DEFAULT_WS_URL,
    apiKey: "",
    jwtToken: "",
  },
};

const listeners = new Set<() => void>();

export const getState = () => state;

export function setState(patch: Partial<State> | ((s: State) => Partial<State>)) {
  const p = typeof patch === "function" ? patch(state) : patch;
  state = { ...state, ...p };
  listeners.forEach((l) => l());
}

export const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => { listeners.delete(l); };
};

export function useStore<T>(sel: (s: State) => T): T {
  return useSyncExternalStore(subscribe, () => sel(state), () => sel(state));
}

export function useModelLabel(): string {
  return useStore((s) => s.ov?.kairos?.label) || "ORCA AI";
}

type BarSink = (b: Bar) => void;
let barSink: BarSink | null = null;
export const setBarSink = (fn: BarSink | null) => (barSink = fn);
const additionalBarSinks = new Set<BarSink>();
export function subscribeBars(fn: BarSink): () => void {
  additionalBarSinks.add(fn);
  return () => additionalBarSinks.delete(fn);
}
export const pushBar = (b: Bar) => {
  barSink?.(b);
  additionalBarSinks.forEach((listener) => listener(b));
};
