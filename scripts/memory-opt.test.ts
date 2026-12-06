import { expect, test } from "bun:test";
import { computeEmaSeries, stepIncrementalEma } from "../src/lib/ema";
import { lruGet, lruSet } from "../src/lib/lru";
import { createPollTask } from "../src/lib/polling";

test("lruSet bounds capacity and lruGet promotes recently accessed entries", () => {
  const map = new Map<string, number>();
  lruSet(map, "A", 1, 3);
  lruSet(map, "B", 2, 3);
  lruSet(map, "C", 3, 3);

  // Touch A so B becomes the oldest untouched key.
  expect(lruGet(map, "A")).toBe(1);
  lruSet(map, "D", 4, 3);

  expect(map.has("B")).toBe(false);
  expect(Array.from(map.keys())).toEqual(["C", "A", "D"]);

  // Updating C moves it to newest; inserting E evicts A.
  lruSet(map, "C", 30, 3);
  lruSet(map, "E", 5, 3);
  expect(map.has("A")).toBe(false);
  expect(map.get("C")).toBe(30);
  expect(Array.from(map.keys())).toEqual(["D", "C", "E"]);
});

test("stepIncrementalEma matches computeEmaSeries on intra-bar ticks and bar rollovers", () => {
  const closes = Array.from({ length: 120 }, (_, i) => 100 + Math.sin(i * 0.17) * 8 + i * 0.25);

  const baselineCloses = closes.slice(0, 80);
  const ema20Seed = computeEmaSeries(baselineCloses, 20);
  const ema50Seed = computeEmaSeries(baselineCloses, 50);

  let prev20 = ema20Seed[ema20Seed.length - 2]!;
  let cur20 = ema20Seed[ema20Seed.length - 1]!;
  let prev50 = ema50Seed[ema50Seed.length - 2]!;
  let cur50 = ema50Seed[ema50Seed.length - 1]!;

  // Simulate multiple intra-bar ticks followed by finalized rollover on each remaining bar.
  for (let i = 80; i < closes.length; i++) {
    prev20 = cur20;
    prev50 = cur50;

    // Intermediate intra-bar price perturbations before final close
    const mid = closes[i] + 3.5;
    cur20 = stepIncrementalEma(prev20, mid, 20);
    cur50 = stepIncrementalEma(prev50, mid, 50);

    // Final close overwrites from prev20/prev50 cleanly
    cur20 = stepIncrementalEma(prev20, closes[i], 20);
    cur50 = stepIncrementalEma(prev50, closes[i], 50);
  }

  const full20 = computeEmaSeries(closes, 20);
  const full50 = computeEmaSeries(closes, 50);
  expect(Math.abs(cur20 - full20[full20.length - 1]!)).toBeLessThan(1e-10);
  expect(Math.abs(cur50 - full50[full50.length - 1]!)).toBeLessThan(1e-10);
});

test("createPollTask pauses when view becomes inactive and resumes on return", async () => {
  let active = true;
  let count = 0;
  const task = createPollTask(async () => { count++; }, () => active);

  await task.tick();
  expect(count).toBe(1);

  active = false;
  await task.tick();
  await task.tick();
  expect(count).toBe(1);

  active = true;
  await task.tick();
  expect(count).toBe(2);
});
