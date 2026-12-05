// Accuracy rules: exchange price strings are shown exactly as delivered (no float re-rounding);
// unknown values render "—", never 0; direction always carries a sign, never colour alone.

export type Num = number | string | null | undefined;

export const isNum = (x: Num): x is number | string =>
  x !== null && x !== undefined && x !== "" && Number.isFinite(Number(x));

export const fx = (x: Num, nd = 2): string =>
  isNum(x) ? Number(x).toLocaleString("en-US", { minimumFractionDigits: nd, maximumFractionDigits: nd }) : "—";

export const sg = (x: Num, nd = 2, suf = ""): string => {
  if (!isNum(x)) return "—";
  const n = Number(x);
  return (n > 0 ? "+" : n < 0 ? "−" : "") + fx(Math.abs(n), nd) + suf;
};

export const ud = (x: Num): string => (isNum(x) ? (Number(x) > 0 ? "up" : Number(x) < 0 ? "dn" : "") : "");

export const usd = (x: Num): string => {
  if (!isNum(x)) return "—";
  const n = Number(x), a = Math.abs(n);
  const s = a >= 1e9 ? (a / 1e9).toFixed(2) + "B" : a >= 1e6 ? (a / 1e6).toFixed(2) + "M" : a >= 1e3 ? (a / 1e3).toFixed(1) + "K" : a.toFixed(0);
  return (n < 0 ? "−" : "") + s;
};

/** Exchange price string -> thousands separators, clean decimals without float noise. */
export const px = (s: Num, maxDec = 6): string => {
  if (s == null || s === "") return "—";
  const n = Number(s);
  if (!Number.isFinite(n)) return "—";
  const rawDec = (String(s).split(".")[1] || "").length;
  const minDec = 2;
  const dec = Math.min(Math.max(rawDec, minDec), maxDec);
  const clean = Number(n.toFixed(dec));
  return clean.toLocaleString("en-US", {
    minimumFractionDigits: minDec,
    maximumFractionDigits: dec,
  });
};

export const decimalsOf = (s: Num, max = 6): number => {
  const f = String(s ?? "").split(".")[1] || "";
  return Math.min(f.length, max);
};

const D = (ts: number) => new Date(ts > 1e11 ? ts : ts * 1000);
export const hhmm = (ts: number) => D(ts).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
export const hhmmss = (ts: number) => D(ts).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
export const dt = (ts: number) => D(ts).toLocaleString("en-GB", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });
export const age = (s: Num): string => {
  if (!isNum(s)) return "—";
  const n = Number(s);
  return n < 1 ? "<1s" : n < 60 ? `${n | 0}s` : n < 3600 ? `${(n / 60) | 0}m` : `${(n / 3600).toFixed(1)}h`;
};
export const hrs = (m: number) => (m >= 60 ? `${m / 60}h` : `${m}m`);
export type MarketSuffix = "PERP" | "SPOT";

export function splitSymbolLabel(sym: string): { base: string; market: MarketSuffix | null } {
  const clean = sym.replace(/^FH_/, "");
  const suffixMatch = clean.match(/_(PERP|SPOT)$/i);
  if (suffixMatch) {
    const rawBase = clean.slice(0, -suffixMatch[0].length);
    const stripped = rawBase.replace(/(USDT|USD|\/USD)$/i, "");
    return {
      base: stripped || rawBase,
      market: suffixMatch[1].toUpperCase() as MarketSuffix,
    };
  }
  return {
    base: clean.replace(/(USDT|USD|\/USD)$/, ""),
    market: null,
  };
}

export const short = (sym: string) => {
  const { base, market } = splitSymbolLabel(sym);
  return market ? `${base} ${market}` : base;
};
export const TFL: Record<string, string> = { "1": "1M", "5": "5M", "15": "15M", "60": "1H", "240": "4H", "D": "1D" };
export const SERIES_C = ["--s1", "--s2", "--s3", "--s4", "--s5"];

export const cssVar = (v: string): string =>
  typeof window === "undefined" ? "" : getComputedStyle(document.documentElement).getPropertyValue(v).trim();
