import { afterEach, expect, test } from "bun:test";
import {
  DARK_SURFACE_STORAGE_KEY,
  LEGACY_THEME_STORAGE_KEY,
  THEME_STORAGE_KEY,
  getThemeSnapshot,
  parseDarkSurface,
  parseThemePreference,
  resolveTheme,
  setDarkSurface,
  setThemePreference,
  subscribeTheme,
  toggleTheme,
} from "../src/lib/theme";
import { vesselCategoryColor } from "../src/components/maritime/model";
import { getTradingViewHeatmapColor } from "../src/components/GlobalMarketHeatmap";

afterEach(() => {
  setThemePreference("dark");
  setDarkSurface("obsidian");
});

test("parseThemePreference defaults to dark, migrates legacy key, and rejects invalid values", () => {
  expect(parseThemePreference(null, null)).toBe("dark");
  expect(parseThemePreference(undefined, undefined)).toBe("dark");
  expect(parseThemePreference("light")).toBe("light");
  expect(parseThemePreference("dark")).toBe("dark");
  expect(parseThemePreference("system")).toBe("system");
  expect(parseThemePreference("invalid", "light")).toBe("light");
  expect(parseThemePreference(null, "light")).toBe("light");
  expect(parseThemePreference("solarized", "sepia")).toBe("dark");
});

test("resolveTheme resolves explicit preferences and tracks OS under system", () => {
  expect(resolveTheme("light", "dark")).toBe("light");
  expect(resolveTheme("dark", "light")).toBe("dark");
  expect(resolveTheme("system", "light")).toBe("light");
  expect(resolveTheme("system", "dark")).toBe("dark");
});

test("parseDarkSurface maps '1' to pitch-black and everything else to obsidian", () => {
  expect(parseDarkSurface("1")).toBe("pitch-black");
  expect(parseDarkSurface("0")).toBe("obsidian");
  expect(parseDarkSurface(null)).toBe("obsidian");
  expect(parseDarkSurface(undefined)).toBe("obsidian");
});

test("setThemePreference, toggleTheme, setDarkSurface, and subscribeTheme update snapshot and persist", () => {
  const memory = new Map<string, string>();
  const prevStorage = (globalThis as any).localStorage;
  (globalThis as any).localStorage = {
    getItem: (k: string) => memory.get(k) ?? null,
    setItem: (k: string, v: string) => {
      memory.set(k, v);
    },
    removeItem: (k: string) => {
      memory.delete(k);
    },
  };

  let notifications = 0;
  const unsubscribe = subscribeTheme(() => {
    notifications += 1;
  });

  try {
    setThemePreference("light");
    expect(getThemeSnapshot().preference).toBe("light");
    expect(getThemeSnapshot().resolved).toBe("light");
    expect(memory.get(THEME_STORAGE_KEY)).toBe("light");
    expect(memory.get(LEGACY_THEME_STORAGE_KEY)).toBe("light");
    expect(notifications).toBe(1);

    // Repeating same preference is a no-op notification
    setThemePreference("light");
    expect(notifications).toBe(1);

    toggleTheme();
    expect(getThemeSnapshot().preference).toBe("dark");
    expect(getThemeSnapshot().resolved).toBe("dark");
    expect(memory.get(THEME_STORAGE_KEY)).toBe("dark");
    expect(memory.get(LEGACY_THEME_STORAGE_KEY)).toBe("dark");
    expect(notifications).toBe(2);

    setDarkSurface("pitch-black");
    expect(getThemeSnapshot().darkSurface).toBe("pitch-black");
    expect(memory.get(DARK_SURFACE_STORAGE_KEY)).toBe("1");
    expect(notifications).toBe(3);

    setDarkSurface("obsidian");
    expect(getThemeSnapshot().darkSurface).toBe("obsidian");
    expect(memory.get(DARK_SURFACE_STORAGE_KEY)).toBe("0");
    expect(notifications).toBe(4);
  } finally {
    unsubscribe();
    setThemePreference("dark");
    setDarkSurface("obsidian");
    if (prevStorage === undefined) {
      delete (globalThis as any).localStorage;
    } else {
      (globalThis as any).localStorage = prevStorage;
    }
  }
});

test("vesselCategoryColor preserves dark defaults and provides high-contrast light colors", () => {
  expect(vesselCategoryColor("tanker")).toBe("#ff6b35");
  expect(vesselCategoryColor("cargo", "dark")).toBe("#00e5ff");
  expect(vesselCategoryColor("tanker", "light")).toBe("#c2410c");
  expect(vesselCategoryColor("cargo", "light")).toBe("#0369a1");
  expect(vesselCategoryColor("passenger", "light")).toBe("#15803d");
});

test("getTradingViewHeatmapColor adapts neutral and mild tiles for light mode", () => {
  const darkFlat = getTradingViewHeatmapColor(0);
  const lightFlat = getTradingViewHeatmapColor(0, "light");
  const lightMissing = getTradingViewHeatmapColor(null, "light");

  expect(darkFlat.bg).toBe("#2a2e39");
  expect(lightFlat).toEqual({ bg: "#e5dfd4", text: "#292524", border: "#f4f1ea" });
  expect(lightMissing).toEqual({ bg: "#e5dfd4", text: "#292524", border: "#f4f1ea" });
  expect(getTradingViewHeatmapColor(5, "light")).toEqual({
    bg: "#0b6e4b",
    text: "#ffffff",
    border: "#f4f1ea",
  });
});
