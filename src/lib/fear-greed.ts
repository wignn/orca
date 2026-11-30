type Score = { score: number };
export type ComponentScore = { name: string; val: number; desc?: string };
export type MarketSentiment = Score & { timestamp: number | null; components: ComponentScore[] };
export type CryptoSentiment = Score & { label: string; timestamp: number };
export type SentimentFeed<T> = { state: 'loading' } | { state: 'unavailable'; error: string }
  | { state: 'ready'; value: T } | { state: 'stale'; value: T; error: string };

function object(value: unknown): Record<string, unknown> | undefined {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
}

function isScore(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 100;
}

export function decodeMarketSentiment(raw: unknown): MarketSentiment {
  const data = object(raw);
  if (!data || !isScore(data.score)) throw new Error('Market source returned an invalid score.');
  const ts = typeof data.ts === 'number' && Number.isSafeInteger(data.ts) && data.ts > 0
    ? data.ts * (data.ts < 1e11 ? 1000 : 1) : null;
  const components = Array.isArray(data.components) ? data.components.flatMap((item) => {
    const part = object(item);
    return part && typeof part.name === 'string' && part.name.trim() && isScore(part.val)
      ? [{ name: part.name, val: part.val, ...(typeof part.desc === 'string' ? { desc: part.desc } : {}) }] : [];
  }) : [];
  return { score: data.score, timestamp: ts !== null && ts <= 8.64e15 ? ts : null, components };
}

export function decodeCryptoSentiment(raw: unknown): CryptoSentiment {
  const data = object(raw);
  if (!data || !isScore(data.score) || !Number.isInteger(data.score) || typeof data.classification !== 'string' || !data.classification.trim()) {
    throw new Error('Crypto source returned an invalid score or classification.');
  }
  const parts = typeof data.timestamp === 'string' && /^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2}) UTC$/.exec(data.timestamp);
  if (!parts) throw new Error('Crypto source returned an invalid timestamp.');
  const iso = `${parts[1]}T${parts[2]}.000Z`;
  const timestamp = Date.parse(iso);
  if (!Number.isFinite(timestamp) || timestamp <= 0 || new Date(timestamp).toISOString() !== iso) {
    throw new Error('Crypto source returned an invalid timestamp.');
  }
  return { score: data.score, label: data.classification.trim(), timestamp };
}

export function updateSentimentFeed<T>(previous: SentimentFeed<T>, result: PromiseSettledResult<T>): SentimentFeed<T> {
  if (result.status === 'fulfilled') return { state: 'ready', value: result.value };
  const error = (result.reason instanceof Error ? result.reason.message : String(result.reason)).slice(0, 180);
  return 'value' in previous ? { state: 'stale', value: previous.value, error } : { state: 'unavailable', error };
}
