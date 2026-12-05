import { useSyncExternalStore } from "react";

export const THEME_STORAGE_KEY = "orca_theme";
export const LEGACY_THEME_STORAGE_KEY = "pia-theme";
export const DARK_SURFACE_STORAGE_KEY = "orca_pitch_black";

export type ThemePreference = "dark" | "light" | "system";
export type ResolvedTheme = "dark" | "light";
export type DarkSurface = "obsidian" | "pitch-black";

export interface ThemeSnapshot {
  preference: ThemePreference;
  resolved: ResolvedTheme;
  systemTheme: ResolvedTheme;
  darkSurface: DarkSurface;
}

/**
 * Parses stored theme preference with fallback to legacy `pia-theme`.
 * Defaults to `"dark"` to preserve ORCA's default institutional dark experience.
 */
export function parseThemePreference(
  raw: string | null | undefined,
  legacyRaw?: string | null
): ThemePreference {
  if (raw === "dark" || raw === "light" || raw === "system") {
    return raw;
  }
  if (legacyRaw === "light" || legacyRaw === "dark") {
    return legacyRaw;
  }
  return "dark";
}

/**
 * Resolves a preference (`dark | light | system`) against the OS color scheme.
 */
export function resolveTheme(
  preference: ThemePreference,
  systemTheme: ResolvedTheme
): ResolvedTheme {
  return preference === "system" ? systemTheme : preference;
}

/**
 * Parses the dark surface mode (`"1"` => `"pitch-black"`, otherwise `"obsidian"`).
 */
export function parseDarkSurface(raw: string | null | undefined): DarkSurface {
  return raw === "1" ? "pitch-black" : "obsidian";
}

function readSystemTheme(): ResolvedTheme {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return "dark";
  }
  try {
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  } catch {
    return "dark";
  }
}

function safeGetStorage(key: string): string | null {
  try {
    if (typeof localStorage === "undefined") return null;
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeSetStorage(key: string, value: string): void {
  try {
    if (typeof localStorage === "undefined") return;
    localStorage.setItem(key, value);
  } catch {
    // Storage may be blocked in restricted browser contexts; ignore.
  }
}

function buildSnapshot(
  preference: ThemePreference,
  systemTheme: ResolvedTheme,
  darkSurface: DarkSurface
): ThemeSnapshot {
  return {
    preference,
    resolved: resolveTheme(preference, systemTheme),
    systemTheme,
    darkSurface,
  };
}

let currentSnapshot: ThemeSnapshot = buildSnapshot(
  parseThemePreference(safeGetStorage(THEME_STORAGE_KEY), safeGetStorage(LEGACY_THEME_STORAGE_KEY)),
  readSystemTheme(),
  parseDarkSurface(safeGetStorage(DARK_SURFACE_STORAGE_KEY))
);

const listeners = new Set<() => void>();
let initialized = false;

/**
 * Applies the active theme snapshot to `document.documentElement` and `<meta name="color-scheme">`.
 */
export function applyThemeToDocument(snapshot: ThemeSnapshot): void {
  if (typeof document === "undefined" || !document.documentElement) return;
  const root = document.documentElement;
  root.setAttribute("data-theme", snapshot.resolved);
  root.setAttribute("data-theme-preference", snapshot.preference);
  root.setAttribute("data-surface", snapshot.darkSurface);
  // Clear legacy inline pitch-black overrides so CSS custom properties stay authoritative.
  root.style.removeProperty("--bg");
  root.style.removeProperty("--panel");

  const meta = document.querySelector('meta[name="color-scheme"]');
  if (meta) {
    meta.setAttribute(
      "content",
      snapshot.preference === "system" ? "light dark" : snapshot.resolved
    );
  }
}

function commitSnapshot(next: ThemeSnapshot): void {
  const unchanged =
    next.preference === currentSnapshot.preference &&
    next.resolved === currentSnapshot.resolved &&
    next.systemTheme === currentSnapshot.systemTheme &&
    next.darkSurface === currentSnapshot.darkSurface;

  applyThemeToDocument(next);
  if (unchanged) return;

  currentSnapshot = next;
  listeners.forEach((listener) => listener());
}

/**
 * Initializes document theme attributes and idempotently attaches OS & cross-window sync listeners.
 */
export function initTheme(): ThemeSnapshot {
  const next = buildSnapshot(
    parseThemePreference(safeGetStorage(THEME_STORAGE_KEY), safeGetStorage(LEGACY_THEME_STORAGE_KEY)),
    readSystemTheme(),
    parseDarkSurface(safeGetStorage(DARK_SURFACE_STORAGE_KEY))
  );
  commitSnapshot(next);

  if (!initialized && typeof window !== "undefined") {
    initialized = true;

    if (typeof window.matchMedia === "function") {
      try {
        const media = window.matchMedia("(prefers-color-scheme: dark)");
        const onMediaChange = (event: MediaQueryListEvent | MediaQueryList) => {
          const nextSystem: ResolvedTheme = event.matches ? "dark" : "light";
          const updated = buildSnapshot(
            currentSnapshot.preference,
            nextSystem,
            currentSnapshot.darkSurface
          );
          if (currentSnapshot.preference === "system") {
            safeSetStorage(LEGACY_THEME_STORAGE_KEY, updated.resolved);
          }
          commitSnapshot(updated);
        };
        if (typeof media.addEventListener === "function") {
          media.addEventListener("change", onMediaChange);
        } else if (typeof media.addListener === "function") {
          media.addListener(onMediaChange);
        }
      } catch {
        // Ignore matchMedia listener errors in headless/test runtimes.
      }
    }

    window.addEventListener("storage", (event: StorageEvent) => {
      if (
        event.key !== null &&
        event.key !== THEME_STORAGE_KEY &&
        event.key !== LEGACY_THEME_STORAGE_KEY &&
        event.key !== DARK_SURFACE_STORAGE_KEY
      ) {
        return;
      }
      const synced = buildSnapshot(
        parseThemePreference(safeGetStorage(THEME_STORAGE_KEY), safeGetStorage(LEGACY_THEME_STORAGE_KEY)),
        readSystemTheme(),
        parseDarkSurface(safeGetStorage(DARK_SURFACE_STORAGE_KEY))
      );
      commitSnapshot(synced);
    });
  }

  return currentSnapshot;
}

export function getThemeSnapshot(): ThemeSnapshot {
  return currentSnapshot;
}

export function setThemePreference(preference: ThemePreference): ThemeSnapshot {
  const next = buildSnapshot(preference, readSystemTheme(), currentSnapshot.darkSurface);
  safeSetStorage(THEME_STORAGE_KEY, next.preference);
  safeSetStorage(LEGACY_THEME_STORAGE_KEY, next.resolved);
  commitSnapshot(next);
  return currentSnapshot;
}

export function setDarkSurface(darkSurface: DarkSurface): ThemeSnapshot {
  const next = buildSnapshot(currentSnapshot.preference, currentSnapshot.systemTheme, darkSurface);
  safeSetStorage(DARK_SURFACE_STORAGE_KEY, darkSurface === "pitch-black" ? "1" : "0");
  commitSnapshot(next);
  return currentSnapshot;
}

export function toggleTheme(): ThemeSnapshot {
  const target: ThemePreference = currentSnapshot.resolved === "dark" ? "light" : "dark";
  return setThemePreference(target);
}

export function subscribeTheme(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useTheme(): ThemeSnapshot {
  return useSyncExternalStore(subscribeTheme, getThemeSnapshot, getThemeSnapshot);
}
