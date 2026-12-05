export type Bounds = [number, number, number, number];
export const worldBounds: Bounds = [-180, -85, 180, 85];
export const isWorldBounds = (box: Bounds) => box.every((value, index) => value === worldBounds[index]);
export type Vessel = {
  mmsi: number; lat: number; lon: number; position_at_ms: number; position_time_source: "received" | "provider";
  name: string | null; call_sign: string | null; destination: string | null; imo: number | null;
  sog: number | null; cog: number | null; heading: number | null; nav_status: number | null;
  type_code: number | null; length_m: number | null; beam_m: number | null; draught_m: number | null;
  eta: [number, number, number, number] | null;
};

const record = (x: unknown): Record<string, unknown> => typeof x === "object" && x !== null && !Array.isArray(x) ? x as Record<string, unknown> : {};
const num = (x: unknown, min: number, max: number) => typeof x === "number" && Number.isFinite(x) && x >= min && x <= max ? x : null;
const integer = (x: unknown, min: number, max: number) => Number.isSafeInteger(x) ? num(x, min, max) : null;
const text = (x: unknown, max: number) => typeof x === "string" && x.length <= max && !/[\p{Cc}\p{Cf}]/u.test(x) ? x || null : null;

export function parseSnapshot(input: unknown) {
  const s = record(input);
  const generated = integer(s.generated_at_ms, 1, Number.MAX_SAFE_INTEGER);
  const stale = integer(s.stale_after_ms, 1, 30 * 60_000);
  const expires = integer(s.expires_after_ms, 1, 30 * 60_000);
  const status = s.status;
  if (s.version !== 1 || s.source !== "AIS Stream" || (status !== "connecting" && status !== "connected" && status !== "reconnecting") ||
    !generated || !stale || !expires || expires <= stale || !Array.isArray(s.coverage) || !s.coverage.length || s.coverage.length > 8 ||
    !Array.isArray(s.vessels) || s.vessels.length > 5000) throw new Error("Invalid AIS snapshot");
  const count = s.coverage.length;
  const coverage = s.coverage.map((box): Bounds => {
    if (!Array.isArray(box) || box.length !== 4) throw new Error("Invalid AIS coverage");
    const [w, south, e, n] = [num(box[0], -180, 180), num(box[1], -85, 85), num(box[2], -180, 180), num(box[3], -85, 85)];
    if (w === null || south === null || e === null || n === null || e <= w || n <= south) throw new Error("Invalid AIS coverage");
    const bounds: Bounds = [w, south, e, n];
    if ((e - w > 30 || n - south > 30) && !(count === 1 && isWorldBounds(bounds))) throw new Error("Invalid AIS coverage");
    return bounds;
  });
  const vessels = new Map<number, Vessel>();
  for (const entry of s.vessels) {
    const v = record(entry);
    const mmsi = integer(v.mmsi, 100_000_000, 999_999_999), lat = num(v.lat, -85, 85), lon = num(v.lon, -180, 180);
    const at = integer(v.position_at_ms, 1, generated), source = v.position_time_source;
    if (mmsi === null || lat === null || lon === null || at === null || generated - at >= expires ||
      (source !== "received" && source !== "provider") || !coverage.some(([w, south, e, n]) => lon >= w && lon <= e && lat >= south && lat <= n)) continue;
    const eta = Array.isArray(v.eta) && v.eta.length === 4 ? [integer(v.eta[0], 1, 12), integer(v.eta[1], 1, 31), integer(v.eta[2], 0, 23), integer(v.eta[3], 0, 59)] : [];
    vessels.set(mmsi, { mmsi, lat, lon, position_at_ms: at, position_time_source: source,
      name: text(v.name, 20), call_sign: text(v.call_sign, 7), destination: text(v.destination, 20), imo: integer(v.imo, 1_000_000, 9_999_999),
      sog: num(v.sog, 0, 102.2), cog: num(v.cog, 0, 359.9), heading: integer(v.heading, 0, 359), nav_status: integer(v.nav_status, 0, 14),
      type_code: integer(v.type_code, 1, 99), length_m: integer(v.length_m, 1, 1022), beam_m: integer(v.beam_m, 1, 126), draught_m: num(v.draught_m, .1, 25.5),
      eta: eta.length === 4 && eta.every(part => part !== null) ? eta as Vessel["eta"] : null });
  }
  return { status, coverage, generated, stale, expires, vessels: [...vessels.values()] };
}

export function vesselType(code: number | null) {
  if (code === null) return "Not reported";
  const special: Record<number, string> = { 30: "Fishing", 31: "Towing", 32: "Large towing", 33: "Dredging / underwater operations", 34: "Diving operations", 35: "Military operations", 36: "Sailing", 37: "Pleasure craft", 50: "Pilot vessel", 51: "Search and rescue", 52: "Tug", 53: "Port tender", 54: "Anti-pollution", 55: "Law enforcement", 58: "Medical transport", 59: "Noncombatant ship" };
  const family = ({ 2: "Wing-in-ground craft", 4: "High-speed craft", 6: "Passenger", 7: "Cargo", 8: "Tanker", 9: "Other" } as Record<number, string>)[Math.floor(code / 10)];
  return `${special[code] ?? family ?? "Unclassified"} (${code})`;
}

export function cargoCategory(code: number | null) {
  if (code === null || ![2, 4, 6, 7, 8, 9].includes(Math.floor(code / 10))) return "Not reported";
  const digit = code % 10;
  return digit >= 1 && digit <= 4 ? `Hazard category ${"ABCD"[digit - 1]}` : "Not reported";
}

export type VesselCategory = "tanker" | "cargo" | "passenger" | "fishing" | "tug" | "pleasure" | "other";

export function resolveVesselCategory(code: number | null): VesselCategory {
  if (code === null) return "other";
  if (code >= 80 && code <= 89) return "tanker";
  if (code >= 70 && code <= 79) return "cargo";
  if (code >= 60 && code <= 69) return "passenger";
  if (code === 30) return "fishing";
  if (code === 52 || code === 31 || code === 32 || code === 50 || code === 53) return "tug";
  if (code === 36 || code === 37) return "pleasure";
  return "other";
}

export function vesselCategoryColor(cat: VesselCategory, theme: "dark" | "light" = "dark"): string {
  if (theme === "light") {
    switch (cat) {
      case "tanker":
        return "#c2410c";
      case "cargo":
        return "#0369a1";
      case "passenger":
        return "#15803d";
      case "fishing":
        return "#a16207";
      case "tug":
        return "#7e22ce";
      case "pleasure":
        return "#be123c";
      default:
        return "#475569";
    }
  }
  switch (cat) {
    case "tanker":
      return "#ff6b35"; // Vibrant Amber-Orange
    case "cargo":
      return "#00e5ff"; // Electric Cyan
    case "passenger":
      return "#4ade80"; // Emerald Green
    case "fishing":
      return "#facc15"; // Yellow
    case "tug":
      return "#c084fc"; // Purple / Violet
    case "pleasure":
      return "#f43f5e"; // Rose
    default:
      return "#94a3b8"; // Slate Gray
  }
}

