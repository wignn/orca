import { invoke } from "@tauri-apps/api/core";

type MarketMethod = "ping" | "price" | "prices" | "candles" | "orderbook" | "tape" | "fear_greed" | "treasury_us10y";

/** Persistent Python data worker; errors propagate rather than inventing prices. */
export function marketPythonRequest<T>(method: MarketMethod, params: Record<string, unknown> = {}): Promise<T> {
  return invoke<T>("market_python_request", { method, params });
}
