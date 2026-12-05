import { invoke } from '@tauri-apps/api/core';
import { canonicalInstrument, tradingViewReference } from './instrument-routing';

export async function tradingViewHistory(symbol: string, timeframe: string, limit?: number, before?: number) {
  if (!tradingViewReference(symbol)) throw new Error('No explicit TradingView reference for this instrument');
  return invoke<any>('tradingview_chart_candles', { symbol: canonicalInstrument(symbol), timeframe, limit, before });
}

export function referenceBars(payload: any) {
  return (payload?.items ?? []).map((bar: any) => ({
    timestamp: Number(bar.time) * 1000,
    open: Number(bar.open), high: Number(bar.high), low: Number(bar.low), close: Number(bar.close),
    volume: Number(bar.volume ?? 0), providerSource: `tradingview:${payload.provider_symbol}`,
    volumeKind: 'unavailable' as const, activityBasis: 'unavailable' as const,
  })).filter(isUsableHistoryBar);
}

export function isUsableHistoryBar(bar: { timestamp: number; open: number; high: number; low: number; close: number }): boolean {
  return [bar.timestamp, bar.open, bar.high, bar.low, bar.close].every((value) => Number.isFinite(value) && value > 0)
    && bar.high >= Math.max(bar.open, bar.close) && bar.low <= Math.min(bar.open, bar.close);
}

export function referenceSource(bars: readonly { timestamp: number; providerSource?: unknown }[]): string | undefined {
  const source = bars.at(-1)?.providerSource;
  return typeof source === 'string' && source.startsWith('tradingview:') ? source : undefined;
}
