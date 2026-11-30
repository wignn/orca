export type TreasuryQuote = {
  symbol: 'US10Y'; provider_symbol: 'TVC:US10Y'; source: 'TradingView';
  last: number; pct: number | null; delayed: boolean | null; stale: boolean;
  received_at: string; exchange_at: string | null; update_mode: string | null; error: string | null;
};

function timestamp(value: unknown): number | undefined {
  if (typeof value !== 'string' || !/(?:Z|[+-]\d{2}:\d{2})$/i.test(value)) return undefined;
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? ms : undefined;
}

export function treasuryObservation(quote: TreasuryQuote) {
  if (quote.symbol !== 'US10Y' || quote.provider_symbol !== 'TVC:US10Y' || quote.source !== 'TradingView' ||
      typeof quote.last !== 'number' || !Number.isFinite(quote.last)) throw new Error('Invalid TradingView US10Y quote');
  return {
    last: quote.last, pct: typeof quote.pct === 'number' && Number.isFinite(quote.pct) ? quote.pct : null,
    source: quote.source, providerSymbol: quote.provider_symbol, updateMode: quote.update_mode ?? undefined,
    delayed: quote.delayed, stale: quote.stale || quote.delayed === true,
    receivedAtMs: timestamp(quote.received_at), sourceTimestampMs: timestamp(quote.exchange_at),
    error: quote.error ?? undefined,
  };
}
