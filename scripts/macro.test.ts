import { expect, test } from "bun:test";
import {
  BASE_MACRO_COUNTRIES,
  MACRO_METRICS,
  getCountryMacro,
  getProceduralCountryMacro,
  getChoroplethColor,
  enrichCountriesGeoJson,
} from "../src/lib/macroData";
import rawCountries from "../src/alpha/components/macromaps/world-countries.json";

test("resolves major countries macro indicators accurately", () => {
  const us = getCountryMacro("US");
  expect(us).not.toBeNull();
  expect(us?.name).toBe("United States");
  expect(us?.policyRate).toBe(4.5);
  expect(us?.inflationYoY).toBe(2.6);
  expect(us?.nominalGdpUsdTrillion).toBeGreaterThan(20);

  const id = getCountryMacro("ID");
  expect(id).not.toBeNull();
  expect(id?.name).toBe("Indonesia");
  expect(id?.policyRate).toBe(6.0);
  expect(id?.policyRateName).toContain("BI-Rate");
  expect(id?.centralBank).toBe("Bank Indonesia");
  expect(id?.inflationYoY).toBe(1.71);
  expect(id?.gdpGrowthYoY).toBe(4.95);

  const cn = getCountryMacro("CHN");
  expect(cn).not.toBeNull();
  expect(cn?.name).toBe("China");
  expect(cn?.policyRate).toBe(3.1);

  const de = getCountryMacro("DEU");
  expect(de).not.toBeNull();
  expect(de?.name).toBe("Germany");
});

test("procedural fallback handles unknown countries without throwing", () => {
  const fallback = getProceduralCountryMacro({
    iso_a2: "XY",
    iso_a3: "XYZ",
    name: "Utopia",
    gdp_md_est: 250000,
    pop_est: 5000000,
    income_grp: "High income",
  });
  expect(fallback.id).toBe("XY");
  expect(fallback.name).toBe("Utopia");
  expect(fallback.policyRate).toBeGreaterThan(0);
  expect(fallback.inflationYoY).toBeGreaterThan(0);
  expect(fallback.debtToGdp).toBeGreaterThan(0);
});

test("choropleth color interpolation works across all metric bounds", () => {
  for (const m of MACRO_METRICS) {
    const minColor = getChoroplethColor(m.minVal, m.id);
    const midColor = getChoroplethColor((m.minVal + m.maxVal) / 2, m.id);
    const maxColor = getChoroplethColor(m.maxVal, m.id);
    expect(minColor).toMatch(/^#[0-9a-fA-F]{6}$/);
    expect(midColor).toMatch(/^#[0-9a-fA-F]{6}$/);
    expect(maxColor).toMatch(/^#[0-9a-fA-F]{6}$/);
  }
});

test("enriches world GeoJSON features with macro properties and choropleth colors", () => {
  const enriched = enrichCountriesGeoJson(rawCountries as any, "inflation");
  expect(enriched.features.length).toBe(rawCountries.features.length);
  const sample = enriched.features.find((f: any) => f.properties?.id === "ID" || f.properties?.iso_a2 === "ID");
  expect(sample).toBeDefined();
  expect(sample?.properties?.macroColor).toMatch(/^#[0-9a-fA-F]{6}$/);
  expect(sample?.properties?.inflation).toBe(1.71);
  expect(sample?.properties?.policyRate).toBe(6.0);
});
