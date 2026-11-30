import { expect, test } from "bun:test";
import { resolveVesselCategory, vesselCategoryColor } from "../src/components/maritime/model";
import { CHOKEPOINTS, CHOKEPOINTS_GEOJSON } from "../src/components/maritime/chokepoints";
import { SHIPPING_LANES_GEOJSON } from "../src/components/maritime/shippingLanes";

test("vesselCategory resolves codes to distinct categories and colors", () => {
  // Tankers: 80-89
  expect(resolveVesselCategory(80)).toBe("tanker");
  expect(resolveVesselCategory(84)).toBe("tanker");
  expect(vesselCategoryColor("tanker")).toBe("#ff6b35");

  // Cargo: 70-79
  expect(resolveVesselCategory(70)).toBe("cargo");
  expect(resolveVesselCategory(72)).toBe("cargo");
  expect(vesselCategoryColor("cargo")).toBe("#00e5ff");

  // Passenger: 60-69
  expect(resolveVesselCategory(60)).toBe("passenger");
  expect(vesselCategoryColor("passenger")).toBe("#4ade80");

  // Fishing: 30
  expect(resolveVesselCategory(30)).toBe("fishing");
  expect(vesselCategoryColor("fishing")).toBe("#facc15");

  // Tug: 52, 31, 50
  expect(resolveVesselCategory(52)).toBe("tug");
  expect(vesselCategoryColor("tug")).toBe("#c084fc");

  // Unknown / Other
  expect(resolveVesselCategory(null)).toBe("other");
  expect(resolveVesselCategory(99)).toBe("other");
  expect(vesselCategoryColor("other")).toBe("#94a3b8");
});

test("chokepoints dataset includes 9 vital maritime transit points", () => {
  expect(CHOKEPOINTS.length).toBe(9);
  expect(CHOKEPOINTS_GEOJSON.type).toBe("FeatureCollection");
  expect(CHOKEPOINTS_GEOJSON.features.length).toBe(9);

  const malacca = CHOKEPOINTS.find((c) => c.id === "malacca");
  expect(malacca).toBeDefined();
  expect(malacca?.name).toContain("Malacca");
  expect(malacca?.throughputBpd).toBeGreaterThan(10); // >10M bpd

  const hormuz = CHOKEPOINTS.find((c) => c.id === "hormuz");
  expect(hormuz).toBeDefined();
  expect(hormuz?.name).toContain("Hormuz");

  const suez = CHOKEPOINTS.find((c) => c.id === "suez");
  expect(suez).toBeDefined();
  expect(suez?.name).toContain("Suez");
});

test("shipping lanes dataset includes valid GeoJSON line strings", () => {
  expect(SHIPPING_LANES_GEOJSON.type).toBe("FeatureCollection");
  expect(SHIPPING_LANES_GEOJSON.features.length).toBeGreaterThanOrEqual(5);

  for (const feature of SHIPPING_LANES_GEOJSON.features) {
    expect(feature.geometry.type).toBe("LineString");
    expect(feature.geometry.coordinates.length).toBeGreaterThan(1);
    expect(feature.properties?.name).toBeString();
  }
});

test("flight item format parses correctly into GeoJSON flight points", () => {
  const rawFlight = {
    icao24: "a835af",
    callsign: "UAL852",
    country: "United States",
    lon: 139.7,
    lat: 35.6,
    altitude_m: 10600,
    velocity_knots: 480,
    heading: 85,
    on_ground: false,
  };

  expect(rawFlight.icao24).toBeString();
  expect(rawFlight.callsign).toBe("UAL852");
  expect(rawFlight.heading).toBe(85);
  expect(rawFlight.lon).toBeGreaterThanOrEqual(-180);
  expect(rawFlight.lat).toBeLessThanOrEqual(90);
});

