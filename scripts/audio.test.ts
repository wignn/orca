import { expect, test } from "bun:test";
import { getAudioConfig, setAudioConfig, playTerminalSound, AUDIO_PRESETS } from "../src/lib/audio";

test("audio config loads with sensible defaults", () => {
  const config = getAudioConfig();
  expect(config.enabled).toBeBoolean();
  expect(config.volume).toBeGreaterThanOrEqual(0);
  expect(config.volume).toBeLessThanOrEqual(1);
  expect(config.clicks).toBeBoolean();
  expect(config.ticks).toBeBoolean();
  expect(config.alerts).toBeBoolean();
});

test("audio config can be updated and saved", () => {
  setAudioConfig({ enabled: false, volume: 0.5, clicks: false });
  const updated = getAudioConfig();
  expect(updated.enabled).toBe(false);
  expect(updated.volume).toBe(0.5);
  expect(updated.clicks).toBe(false);

  // Restore defaults
  setAudioConfig({ enabled: true, volume: 0.7, clicks: true });
});

test("playTerminalSound handles unknown sounds safely without throwing", () => {
  expect(() => playTerminalSound("click")).not.toThrow();
  expect(() => playTerminalSound("tick")).not.toThrow();
  expect(() => playTerminalSound("alert")).not.toThrow();
  expect(() => playTerminalSound("fill")).not.toThrow();
  expect(() => playTerminalSound("invalid" as any)).not.toThrow();
});
