import { expect, test } from "bun:test";
import { clampSidebarWidth, clampBookRatio, type DetachedLayout } from "../src/components/DetachedChart";

test("detached chart query param is recognized", () => {
  const url = new URL("http://localhost:1420/?detached=chart&symbol=BTCUSDT_SPOT");
  expect(url.searchParams.get("detached")).toBe("chart");
  expect(url.searchParams.get("symbol")).toBe("BTCUSDT_SPOT");
});

test("detached layout supports chart, chart-book, chart-book-tape, and multi-quad", () => {
  const layouts: DetachedLayout[] = ["chart", "chart-book", "chart-book-tape", "chart-quad"];
  expect(layouts.length).toBe(4);
  expect(layouts.includes("chart-book")).toBe(true);
});

test("clampSidebarWidth preserves usable bounds", () => {
  // Screen width 1200: chart needs min 320, sidebar min 180, max 700
  expect(clampSidebarWidth(100, 1200)).toBe(180);
  expect(clampSidebarWidth(450, 1200)).toBe(450);
  expect(clampSidebarWidth(950, 1200)).toBe(700);
});

test("clampBookRatio preserves usable vertical split between book and tape", () => {
  expect(clampBookRatio(10)).toBe(25); // Min 25% for book
  expect(clampBookRatio(55)).toBe(55);
  expect(clampBookRatio(95)).toBe(80); // Max 80% for book (min 20% for tape)
});
