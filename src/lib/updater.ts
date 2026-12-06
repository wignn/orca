import { APP_VERSION } from "./app-version";

export type AppUpdaterStatusKind =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "downloaded"
  | "installing"
  | "up-to-date"
  | "error";

export interface AppUpdaterState {
  status: AppUpdaterStatusKind;
  currentVersion: string;
  availableVersion?: string;
  releaseNotes?: string;
  progressPercent?: number;
  error?: string;
  silent?: boolean;
  dismissed: boolean;
  checkedAt?: number;
}

export interface UpdaterDownloadEvent {
  event: "Started" | "Progress" | "Finished";
  data?: {
    contentLength?: number;
    chunkLength?: number;
  };
}

export interface UpdaterHandleLike {
  available?: boolean;
  version?: string;
  currentVersion?: string;
  body?: string;
  download?: (
    onEvent?: (event: UpdaterDownloadEvent) => void,
    options?: { timeout?: number },
  ) => Promise<void>;
  install?: (options?: { restartAfterInstall?: boolean }) => Promise<void>;
  downloadAndInstall?: (
    onEvent?: (event: UpdaterDownloadEvent) => void,
    options?: { timeout?: number; restartAfterInstall?: boolean },
  ) => Promise<void>;
}

const INITIAL_ESTIMATED_INSTALLER_BYTES = 120_000_000;
const INSTALLER_DOWNLOAD_TIMEOUT_MS = 300_000;

let state: AppUpdaterState = {
  status: "idle",
  currentVersion: APP_VERSION,
  dismissed: false,
};

let activeUpdate: UpdaterHandleLike | null = null;
let inFlightCheck: Promise<AppUpdaterState> | null = null;
const listeners = new Set<(next: AppUpdaterState) => void>();

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean((window as any).__TAURI_INTERNALS__);
}

function setStateAndNotify(patch: Partial<AppUpdaterState>): AppUpdaterState {
  state = { ...state, ...patch };
  for (const listener of listeners) {
    try {
      listener(state);
    } catch {
      // Ignore subscriber errors during unmount/HMR transitions.
    }
  }
  return state;
}

export function getUpdaterState(): AppUpdaterState {
  return state;
}

export function subscribeUpdater(listener: (next: AppUpdaterState) => void): () => void {
  listeners.add(listener);
  try {
    listener(state);
  } catch {
    // Ignore initial notification errors.
  }
  return () => {
    listeners.delete(listener);
  };
}

export function dismissUpdaterBanner(): void {
  setStateAndNotify({ dismissed: true });
}

export function formatReleaseNotesPreview(body?: string, maxLines = 4): string[] {
  if (!body || maxLines <= 0) return [];
  const lines = body
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => {
      if (!line) return false;
      if (/^#{1,6}\s/.test(line)) return false;
      if (/^[-*_]{3,}$/.test(line)) return false;
      return true;
    })
    .map((line) =>
      line
        .replace(/^[-*+]\s+/, "")
        .replace(/\*\*([^*]+)\*\*/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
        .trim(),
    )
    .filter(Boolean);
  return lines.slice(0, maxLines);
}

export async function checkForUpdates(options: {
  silent?: boolean;
  checker?: () => Promise<UpdaterHandleLike | null>;
} = {}): Promise<AppUpdaterState> {
  if (inFlightCheck) return inFlightCheck;

  const silent = Boolean(options.silent);
  inFlightCheck = (async () => {
    if (!options.checker && !isTauriRuntime()) {
      activeUpdate = null;
      if (silent) {
        return setStateAndNotify({
          status: "up-to-date",
          silent: true,
          error: undefined,
          checkedAt: Date.now(),
        });
      }
      return setStateAndNotify({
        status: "error",
        silent: false,
        dismissed: false,
        error: "Desktop runtime required for automatic updates.",
        checkedAt: Date.now(),
      });
    }

    let resolvedVersion = state.currentVersion || APP_VERSION;
    if (!options.checker && isTauriRuntime()) {
      try {
        const { getVersion } = await import("@tauri-apps/api/app");
        const v = await getVersion();
        if (typeof v === "string" && v.trim()) {
          resolvedVersion = v.trim();
        }
      } catch {
        // Fallback cleanly to APP_VERSION when running outside full Tauri bundle.
      }
    }

    setStateAndNotify({
      status: "checking",
      currentVersion: resolvedVersion,
      silent,
      error: undefined,
    });

    try {
      let update: UpdaterHandleLike | null = null;
      if (options.checker) {
        update = await options.checker();
      } else {
        const { check } = await import("@tauri-apps/plugin-updater");
        update = (await check()) as unknown as UpdaterHandleLike | null;
      }

      if (update && update.available !== false && update.version) {
        activeUpdate = update;
        return setStateAndNotify({
          status: "available",
          currentVersion: update.currentVersion || resolvedVersion,
          availableVersion: update.version,
          releaseNotes: update.body || "",
          progressPercent: undefined,
          error: undefined,
          silent,
          dismissed: false,
          checkedAt: Date.now(),
        });
      }

      activeUpdate = null;
      return setStateAndNotify({
        status: "up-to-date",
        currentVersion: update?.currentVersion || resolvedVersion,
        availableVersion: undefined,
        releaseNotes: undefined,
        progressPercent: undefined,
        error: undefined,
        silent,
        checkedAt: Date.now(),
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      return setStateAndNotify({
        status: "error",
        silent,
        dismissed: silent ? state.dismissed : false,
        error: msg || "Update check failed.",
        checkedAt: Date.now(),
      });
    }
  })().finally(() => {
    inFlightCheck = null;
  });

  return inFlightCheck;
}

export async function downloadAndInstallUpdate(): Promise<boolean> {
  if (!activeUpdate) return false;
  if (state.status === "downloading" || state.status === "installing") {
    return false;
  }

  let downloaded = 0;
  let contentLength = 0;

  setStateAndNotify({
    status: "downloading",
    progressPercent: 0,
    error: undefined,
    silent: false,
    dismissed: false,
  });

  const handleEvent = (ev: UpdaterDownloadEvent) => {
    if (ev.event === "Started") {
      contentLength = ev.data?.contentLength ?? 0;
      setStateAndNotify({ status: "downloading", progressPercent: 1 });
    } else if (ev.event === "Progress") {
      downloaded += ev.data?.chunkLength ?? 0;
      const total = contentLength > 0 ? contentLength : INITIAL_ESTIMATED_INSTALLER_BYTES;
      const pct = Math.min(99, Math.max(1, Math.round((downloaded / total) * 100)));
      setStateAndNotify({ status: "downloading", progressPercent: pct });
    } else if (ev.event === "Finished") {
      setStateAndNotify({ status: "downloaded", progressPercent: 100 });
    }
  };

  try {
    if (
      typeof activeUpdate.download === "function" &&
      typeof activeUpdate.install === "function"
    ) {
      await activeUpdate.download(handleEvent, { timeout: INSTALLER_DOWNLOAD_TIMEOUT_MS });
      setStateAndNotify({ status: "installing", progressPercent: 100 });
      await activeUpdate.install({ restartAfterInstall: true });
      return true;
    }

    if (typeof activeUpdate.downloadAndInstall === "function") {
      await activeUpdate.downloadAndInstall(handleEvent, {
        timeout: INSTALLER_DOWNLOAD_TIMEOUT_MS,
        restartAfterInstall: true,
      });
      setStateAndNotify({ status: "installing", progressPercent: 100 });
      return true;
    }

    setStateAndNotify({
      status: "error",
      silent: false,
      dismissed: false,
      error: "Updater handle does not support download.",
    });
    return false;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    setStateAndNotify({
      status: "error",
      silent: false,
      dismissed: false,
      error: msg || "Failed to install update.",
    });
    return false;
  }
}

export function resetUpdaterForTests(): void {
  activeUpdate = null;
  inFlightCheck = null;
  listeners.clear();
  state = {
    status: "idle",
    currentVersion: APP_VERSION,
    dismissed: false,
  };
}
