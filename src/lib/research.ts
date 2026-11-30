import { analyticsWatchlist, parsePrivateAnalyticsCommand } from './private-analytics-dev';

export type ResearchResult = {
  kind: 'research'; source: string; asOfMs: number; benchmark: string; windowDays: number;
  windowStartCloseMs: number | null; windowEndCloseMs: number | null;
  benchmarkSamples: number; benchmarkReturnPct: number | null;
  scan: { symbol: string; samples: number; lastCloseMs: number | null; coverage: string;
    returnPct: number | null; relativeVolume: number | null; breakout: boolean | null }[];
  pairs: { left: string; right: string; samples: number; correlation: number | null; windowDays: number }[];
  strength: { symbol: string; samples: number; matchedCloses: number; firstCloseMs: number | null;
    lastCloseMs: number | null; returnPct: number | null; excessPctPoints: number | null; reason: string }[];
};

export function researchCommand(active: string | null, benchmark: string, catalog: string[], watchlist: string[]) {
  const known = new Set(catalog);
  if (!active || !known.has(active)) return { error: 'Select an exact catalog instrument before running Research.' };
  if (!known.has(benchmark)) return { error: 'Choose a benchmark from the catalog.' };
  if (![active, benchmark].every((code) => analyticsWatchlist(catalog, [code]).includes(code))) {
    return { error: 'Select valid exact catalog instruments.' };
  }
  const checked = parsePrivateAnalyticsCommand(`CORR ${benchmark} ${active}`, catalog, []);
  if (benchmark !== active && (!checked || 'error' in checked)) return { error: 'Select valid exact catalog instruments.' };
  const watched = analyticsWatchlist(catalog, watchlist).filter((s) => known.has(s));
  const all = [...new Set([benchmark, active, ...watched])];
  if (all.length < 2) return { error: 'Choose a different benchmark or add another watchlist instrument.' };
  return { kind: 'research' as const, symbols: all.slice(0, 30), omitted: Math.max(0, all.length - 30) };
}

export const researchNumber = (n: number | null | undefined, suffix = '') =>
  typeof n === 'number' && Number.isFinite(n) ? `${n.toFixed(2)}${suffix}` : 'N/A';
export const researchUtc = (n: number | null | undefined) =>
  typeof n === 'number' && Number.isFinite(n) && Number.isFinite(new Date(n).getTime())
    ? new Date(n).toISOString().replace('T', ' ').slice(0, 16) : 'N/A';
