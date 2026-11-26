import { expect, test } from "bun:test";
import { cargoCategory, parseSnapshot, vesselType, worldBounds } from "../src/components/maritime/model";

const now = Date.UTC(2026, 10, 26, 12);
const base = { version: 1, source: "AIS Stream", status: "connected", generated_at_ms: now,
  coverage: [[103, .5, 105, 2]], stale_after_ms: 300_000, expires_after_ms: 1_800_000 };
const vessel = { mmsi: 123456789, lat: 1.21, lon: 104, position_at_ms: now - 3000, position_time_source: "provider",
  name: "Fixture", sog: 0, type_code: 82, heading: 511, destination: "Example Port" };

test("rejects wrong snapshots and filters invalid, expired, or out-of-region vessel reports", () => {
  expect(() => parseSnapshot({ ...base, coverage: [], vessels: [] })).toThrow();
  expect(() => parseSnapshot({ ...base, status: "live", vessels: [] })).toThrow();
  const parsed = parseSnapshot({ ...base, vessels: [vessel, { ...vessel, mmsi: 123456788, lon: 106 },
    { ...vessel, mmsi: 123456787, position_at_ms: now - base.expires_after_ms }] });
  expect(parsed.vessels).toHaveLength(1);
  expect(parsed.vessels[0]).toMatchObject({ name: "Fixture", sog: 0, heading: null, imo: null });
});

test("reports vessel and cargo categories independently without inferring onboard cargo", () => {
  expect(vesselType(82)).toBe("Tanker (82)");
  expect(cargoCategory(82)).toBe("Hazard category B");
  expect(cargoCategory(80)).toBe("Not reported");
  expect(cargoCategory(52)).toBe("Not reported");
  expect(cargoCategory(null)).toBe("Not reported");
});

test("accepts explicit world coverage without relaxing the regional bounds check", () => {
  const vessels = [vessel, { ...vessel, mmsi: 123456788, lat: 38, lon: -122 }];
  expect(parseSnapshot({ ...base, coverage: [worldBounds], vessels }).vessels).toHaveLength(2);
  expect(() => parseSnapshot({ ...base, coverage: [worldBounds, ...base.coverage], vessels })).toThrow();
  expect(() => parseSnapshot({ ...base, coverage: [[-90, -85, 90, 85]], vessels })).toThrow();
});
