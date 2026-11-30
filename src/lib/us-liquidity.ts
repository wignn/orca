const dayMs = 86_400_000;
const series = ['WALCL', 'WTREGEN', 'RRPONTSYD'] as const;
type Series = typeof series[number];
type Data = Record<string, unknown>;
export type UsLiquidity = {
  source: 'provider' | 'fred'; asOf: string; score: number | null; label: string | null;
  net: number | null; trend: number | null; fed: number | null; tga: number | null; rrp: number | null;
};

const object = (value: unknown): Data => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Data : {};
const number = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value);
const nonnegative = (value: unknown): value is number => number(value) && value >= 0;

function validDate(value: unknown): value is string {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const stamp = Date.parse(value);
  return Number.isFinite(stamp) && new Date(stamp).toISOString().slice(0, 10) === value;
}

function providerData(payload: unknown): UsLiquidity {
  const data = object(payload);
  const { score, label, net_liquidity: net, trend } = data;
  if (!number(score) || !Number.isInteger(score) || score < 0 || score > 100 || typeof label !== 'string' || !label.trim() || !number(net) || !number(trend)) {
    throw new Error('Invalid liquidity score');
  }
  const components = Array.isArray(data.components) ? data.components.map(object) : [];
  const [fed, tga, rrp] = series.map((id) => {
    const row = components.find((candidate) => candidate.series === id);
    if (!row || row.unit !== 'T' || !nonnegative(row.value) || !validDate(row.date)) throw new Error('Missing liquidity component');
    return { value: row.value, date: row.date };
  });
  const dates = Array.isArray(data.history) ? data.history.map((row) => object(row).date).filter(validDate).sort() : [];
  return { source: 'provider', asOf: dates.at(-1) ?? fed.date, score, label, net, trend, fed: fed.value, tga: tga.value, rrp: rrp.value };
}

function parseSeries(csv: unknown, id: Series): Map<string, number> {
  const readings = new Map<string, number>();
  if (typeof csv !== 'string') return readings;
  const [header, ...lines] = csv.trim().split(/\r?\n/);
  if (header !== `observation_date,${id}` && header !== `DATE,${id}`) return readings;
  const divisor = id === 'RRPONTSYD' ? 1_000 : 1_000_000;
  for (const line of lines) {
    const [date, raw] = line.split(',');
    const value = raw?.trim() ? Number(raw) : NaN;
    if (validDate(date) && nonnegative(value)) readings.set(date, value / divisor);
  }
  return readings;
}

function fredData(payload: unknown): UsLiquidity {
  const csv = object(payload);
  const [fed, tga, rrp] = series.map((id) => parseSeries(csv[id], id));
  const repoDates = [...rrp.keys()].sort();
  const weekly = [...fed.keys()].filter((date) => tga.has(date)).sort();
  const at = (date: string) => {
    const index = repoDates.findIndex((value) => value > date);
    const repoDate = index === -1 ? repoDates.at(-1) : repoDates[index - 1];
    const r = repoDate && Date.parse(date) - Date.parse(repoDate) <= 7 * dayMs ? rrp.get(repoDate) ?? null : null;
    const f = fed.get(date) ?? null, t = tga.get(date) ?? null;
    return { fed: f, tga: t, rrp: r, net: f !== null && t !== null && r !== null ? f - t - r : null };
  };
  const date = weekly.at(-1) ?? [...fed.keys(), ...tga.keys()].sort().at(-1) ?? repoDates.at(-1);
  if (!date) throw new Error('No FRED liquidity readings');
  const latest = at(date);
  const prior = at(new Date(Date.parse(date) - 28 * dayMs).toISOString().slice(0, 10));
  return { source: 'fred', asOf: date, score: null, label: null, ...latest,
    trend: latest.net !== null && prior.net !== null ? latest.net - prior.net : null };
}

export function decodeUsLiquidity(payload: unknown): UsLiquidity {
  const data = object(payload);
  return 'provider' in data ? providerData(data.provider) : fredData(data.csv);
}

export function formatLiquidityUsd(value: number | null): string {
  if (value === null) return 'N/A';
  const size = Math.abs(value);
  const [scale, suffix] = size >= 1 ? [1, 'T'] as const : [1_000, 'B'] as const;
  const amount = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 }).format(size * scale);
  return `${value < 0 ? '-' : ''}$${amount}${suffix}`;
}
