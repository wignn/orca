export function computeEmaSeries(vals: number[], period: number): (number | null)[] {
  const k = 2 / (period + 1);
  const out: (number | null)[] = [];
  let e: number | null = null;
  for (let i = 0; i < vals.length; i++) {
    const v = vals[i];
    e = e === null ? v : v * k + e * (1 - k);
    out.push(i >= period - 1 ? e : null);
  }
  return out;
}

export function stepIncrementalEma(prevEma: number, close: number, period: number): number {
  const k = 2 / (period + 1);
  return close * k + prevEma * (1 - k);
}
