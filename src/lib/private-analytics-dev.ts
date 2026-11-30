export type PrivateAnalyticsCommand = { kind: 'scan' | 'corr'; symbols: string[] };
export type AnalyticsSubmit = (raw: string) => Promise<{ handled: boolean; error?: string }>;
type Coverage = { symbol: string; samples: number; lastCloseMs: number | null; coverage: string };
export type ScanResult = { kind: 'scan'; rows: (Coverage & { returnPct: number | null; relativeVolume: number | null; breakout: boolean | null })[] };
export type CorrResult = { kind: 'corr'; windowDays: number; pairs: { left: string; right: string; samples: number; correlation: number | null; windowDays?: number }[]; series: Coverage[] };
export type AnalyticsResult = { source: string; asOfMs: number } & (ScanResult | CorrResult);

let pending: Promise<unknown> = Promise.resolve();

export function queueAnalytics<T>(run: () => Promise<T>, current = () => true): Promise<T | undefined> {
  const next = pending.then(() => current() ? run() : undefined);
  pending = next.catch(() => {});
  return next;
}

const symbolPattern = /^[A-Z0-9_./:-]{1,64}$/;
const benchmarkKey = 'orca.analytics.benchmark';
export const defaultCorrelationBenchmark = 'DXY';

function validSymbol(code: string) {
  return symbolPattern.test(code) && !code.split('/').some((part) => part === '.' || part === '..');
}

export function loadCorrelationBenchmark(storage?: Pick<Storage, 'getItem'>): string {
  try {
    const code = (storage ?? localStorage).getItem(benchmarkKey);
    if (code && validSymbol(code)) return code;
  } catch { /* Storage is optional. */ }
  return defaultCorrelationBenchmark;
}

export function saveCorrelationBenchmark(value: string, storage?: Pick<Storage, 'setItem'>): void {
  const code = value.trim().toUpperCase();
  if (validSymbol(code)) {
    try { (storage ?? localStorage).setItem(benchmarkKey, code); } catch { /* Keep the selection for this session. */ }
  }
}

export function correlationForChart(symbol: string | null, benchmark: string, catalog: string[]): string | null {
  if (!symbol) return null;
  const raw = `CORR ${symbol} ${benchmark}`;
  const command = parsePrivateAnalyticsCommand(raw, catalog, []);
  return command && 'kind' in command ? raw : null;
}

export function analyticsWatchlist(catalog: string[], watchlist: string[]): string[] {
  const known = new Set(catalog.map((code) => code.trim().toUpperCase()));
  return [...new Set(watchlist.map((code) => code.trim().toUpperCase()).filter((code) => validSymbol(code) && known.has(code)))];
}

export function parsePrivateAnalyticsCommand(
  raw: string,
  catalog: string[],
  watchlist: string[],
): PrivateAnalyticsCommand | { error: string } | null {
  const [command, ...args] = raw.trim().toUpperCase().split(/\s+/);
  if (command !== 'SCAN' && command !== 'CORR') return null;
  const known = new Set(catalog.map((code) => code.trim().toUpperCase()));
  const valid = (code: string) => symbolPattern.test(code) && !code.split('/').some((part) => part === '.' || part === '..') && known.has(code);
  if (command === 'SCAN') {
    if (args.length) return { error: 'Enter SCAN without arguments to use the active watchlist.' };
    const symbols = analyticsWatchlist(catalog, watchlist).slice(0, 30);
    return symbols.length ? { kind: 'scan', symbols } : { error: 'Load the watchlist before running SCAN.' };
  }
  if (args.length < 2 || args.length > 8 || new Set(args).size !== args.length || !args.every(valid)) {
    return { error: 'Enter CORR followed by 2 to 8 distinct catalog symbols.' };
  }
  return { kind: 'corr', symbols: args };
}
