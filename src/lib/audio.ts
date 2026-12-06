/**
 * Institutional Terminal Audio Engine - Synthesized Web Audio API
 * Generates low-latency terminal audio cues (mechanical clicks, price tick blips, alert chimes)
 * without external audio assets.
 */

export type SoundType = "click" | "tick" | "alert" | "fill" | "error";

export interface AudioConfig {
  enabled: boolean;
  volume: number; // 0.0 - 1.0
  clicks: boolean;
  ticks: boolean;
  alerts: boolean;
}

const STORAGE_KEY = "orca_audio_config";

const DEFAULT_CONFIG: AudioConfig = {
  enabled: false, // Default muted for institutional quietness
  volume: 0.65,
  clicks: true,
  ticks: false,
  alerts: true,
};

let audioCtx: AudioContext | null = null;
let cachedConfig: AudioConfig = { ...DEFAULT_CONFIG };

export function loadConfig(): AudioConfig {
  try {
    if (typeof localStorage === "undefined") return { ...cachedConfig };
    const saved = localStorage.getItem(STORAGE_KEY);
    if (!saved) return { ...DEFAULT_CONFIG };
    const parsed = JSON.parse(saved);
    return {
      enabled: typeof parsed.enabled === "boolean" ? parsed.enabled : DEFAULT_CONFIG.enabled,
      volume: typeof parsed.volume === "number" && parsed.volume >= 0 && parsed.volume <= 1 ? parsed.volume : DEFAULT_CONFIG.volume,
      clicks: typeof parsed.clicks === "boolean" ? parsed.clicks : DEFAULT_CONFIG.clicks,
      ticks: typeof parsed.ticks === "boolean" ? parsed.ticks : DEFAULT_CONFIG.ticks,
      alerts: typeof parsed.alerts === "boolean" ? parsed.alerts : DEFAULT_CONFIG.alerts,
    };
  } catch {
    return { ...DEFAULT_CONFIG };
  }
}

// Initialize cachedConfig from localStorage if available
cachedConfig = loadConfig();

// Sync configuration across multiple windows and tabs
if (typeof window !== "undefined") {
  window.addEventListener("storage", (e) => {
    if (e.key === STORAGE_KEY) {
      cachedConfig = loadConfig();
      if (!cachedConfig.enabled && audioCtx && audioCtx.state === "running") {
        audioCtx.suspend().catch(() => {});
      }
    }
  });
}

export function getAudioConfig(): AudioConfig {
  cachedConfig = loadConfig();
  return { ...cachedConfig };
}

export function setAudioConfig(patch: Partial<AudioConfig>): void {
  const current = loadConfig();
  cachedConfig = { ...current, ...patch };
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(cachedConfig));
      window.dispatchEvent(new CustomEvent("orca-audio-update", { detail: cachedConfig }));
    }
  } catch {
    // Ignore storage errors
  }

  // Suspend context immediately when disabled
  if (!cachedConfig.enabled && audioCtx && audioCtx.state === "running") {
    audioCtx.suspend().catch(() => {});
  }
}

function getContext(): AudioContext | null {
  if (typeof window === "undefined") return null;
  const AudioContextClass = window.AudioContext || (window as any).webkitAudioContext;
  if (!AudioContextClass) return null;
  if (!audioCtx || audioCtx.state === "closed") {
    try {
      audioCtx = new AudioContextClass();
    } catch {
      return null;
    }
  }
  if (audioCtx && audioCtx.state === "suspended") {
    audioCtx.resume().catch(() => {});
  }
  return audioCtx;
}

/**
 * Play a synthesized sound effect.
 * Strictly respects enabled state and volume level across all windows.
 */
export function playTerminalSound(type: SoundType, forceCategory = false): void {
  // Always query fresh config
  const cfg = loadConfig();

  // Hard master mute: under NO circumstances will sound play if master is disabled
  if (!cfg.enabled) {
    if (audioCtx && audioCtx.state === "running") {
      audioCtx.suspend().catch(() => {});
    }
    return;
  }

  const masterVol = Math.max(0, Math.min(1, cfg.volume));
  if (masterVol <= 0.001) return;

  if (!forceCategory) {
    if (type === "click" && !cfg.clicks) return;
    if (type === "tick" && !cfg.ticks) return;
    if ((type === "alert" || type === "fill" || type === "error") && !cfg.alerts) return;
  }

  const ctx = getContext();
  if (!ctx) return;

  const now = ctx.currentTime;

  try {
    switch (type) {
      case "click": {
        // High-pitched subtle mechanical click (850Hz dropping to 150Hz in 25ms)
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = "sine";
        osc.frequency.setValueAtTime(850, now);
        osc.frequency.exponentialRampToValueAtTime(150, now + 0.025);

        gain.gain.setValueAtTime(0.35 * masterVol, now);
        gain.gain.exponentialRampToValueAtTime(0.001, now + 0.025);

        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.onended = () => { try { osc.disconnect(); gain.disconnect(); } catch {} };
        osc.start(now);
        osc.stop(now + 0.03);
        break;
      }

      case "tick": {
        // Crisp terminal price pulse blip (960Hz dropping to 800Hz over 45ms)
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = "sine";
        osc.frequency.setValueAtTime(960, now);
        osc.frequency.exponentialRampToValueAtTime(800, now + 0.045);

        gain.gain.setValueAtTime(0.35 * masterVol, now);
        gain.gain.exponentialRampToValueAtTime(0.001, now + 0.045);

        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.onended = () => { try { osc.disconnect(); gain.disconnect(); } catch {} };
        osc.start(now);
        osc.stop(now + 0.05);
        break;
      }

      case "alert": {
        // Dual-tone financial chime (D5: 587.33Hz -> A5: 880Hz)
        const osc1 = ctx.createOscillator();
        const osc2 = ctx.createOscillator();
        const gain = ctx.createGain();

        osc1.type = "sine";
        osc1.frequency.setValueAtTime(587.33, now);

        osc2.type = "sine";
        osc2.frequency.setValueAtTime(880, now + 0.08);

        gain.gain.setValueAtTime(0.25 * masterVol, now);
        gain.gain.setValueAtTime(0.35 * masterVol, now + 0.08);
        gain.gain.exponentialRampToValueAtTime(0.001, now + 0.35);

        osc1.connect(gain);
        osc2.connect(gain);
        gain.connect(ctx.destination);
        osc1.onended = () => { try { osc1.disconnect(); } catch {} };
        osc2.onended = () => { try { osc2.disconnect(); gain.disconnect(); } catch {} };

        osc1.start(now);
        osc1.stop(now + 0.08);
        osc2.start(now + 0.08);
        osc2.stop(now + 0.36);
        break;
      }

      case "fill": {
        // Trade execution fill tone: upward arpeggio (C5 -> E5 -> G5)
        const notes = [523.25, 659.25, 783.99];
        notes.forEach((freq, idx) => {
          const osc = ctx.createOscillator();
          const gain = ctx.createGain();
          const noteTime = now + idx * 0.04;

          osc.type = "triangle";
          osc.frequency.setValueAtTime(freq, noteTime);

          gain.gain.setValueAtTime(0.25 * masterVol, noteTime);
          gain.gain.exponentialRampToValueAtTime(0.001, noteTime + 0.12);

          osc.connect(gain);
          gain.connect(ctx.destination);
          osc.onended = () => { try { osc.disconnect(); gain.disconnect(); } catch {} };

          osc.start(noteTime);
          osc.stop(noteTime + 0.13);
        });
        break;
      }

      case "error": {
        // Low double-buzz for invalid command (180Hz)
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = "sawtooth";
        osc.frequency.setValueAtTime(180, now);

        gain.gain.setValueAtTime(0.2 * masterVol, now);
        gain.gain.exponentialRampToValueAtTime(0.001, now + 0.09);

        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.onended = () => { try { osc.disconnect(); gain.disconnect(); } catch {} };
        osc.start(now);
        osc.stop(now + 0.1);
        break;
      }
    }
  } catch (err) {
    console.debug("[Audio] Failed to synthesize sound:", err);
  }
}
