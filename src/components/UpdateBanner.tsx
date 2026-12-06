import { useEffect, useState } from "react";
import {
  checkForUpdates,
  dismissUpdaterBanner,
  downloadAndInstallUpdate,
  formatReleaseNotesPreview,
  getUpdaterState,
  subscribeUpdater,
  type AppUpdaterState,
} from "../lib/updater";

const INITIAL_CHECK_DELAY_MS = 6_000;
const PERIODIC_CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000;

export function UpdateBanner() {
  const [updater, setUpdater] = useState<AppUpdaterState>(() => getUpdaterState());

  useEffect(() => {
    const unsub = subscribeUpdater(setUpdater);
    if (typeof window === "undefined" || !(window as any).__TAURI_INTERNALS__) {
      return unsub;
    }

    const startupTimer = setTimeout(() => {
      void checkForUpdates({ silent: true });
    }, INITIAL_CHECK_DELAY_MS);
    const interval = setInterval(() => {
      void checkForUpdates({ silent: true });
    }, PERIODIC_CHECK_INTERVAL_MS);

    return () => {
      unsub();
      clearTimeout(startupTimer);
      clearInterval(interval);
    };
  }, []);

  const visible =
    !updater.dismissed &&
    (updater.status === "available" ||
      updater.status === "downloading" ||
      updater.status === "downloaded" ||
      updater.status === "installing" ||
      (updater.status === "error" && !updater.silent));

  if (!visible) return null;

  const isError = updater.status === "error";
  const isDownloading = updater.status === "downloading";
  const isInstalling = updater.status === "installing";
  const pct = Math.min(100, Math.max(0, updater.progressPercent ?? 0));
  const notes = formatReleaseNotesPreview(updater.releaseNotes, 3);

  return (
    <aside
      role="status"
      aria-live="polite"
      aria-label="Application Update"
      style={{
        position: "fixed",
        right: 14,
        bottom: 34,
        zIndex: 1200,
        width: 330,
        background: "var(--panel)",
        border: `1px solid ${isError ? "var(--down)" : "var(--amber)"}`,
        boxShadow: "var(--shadow-elevated)",
        fontFamily: "var(--mono)",
        fontSize: "11px",
        color: "var(--text)",
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          padding: "6px 10px",
          background: "var(--bar)",
          borderBottom: "1px solid var(--line)",
        }}
      >
        <span style={{ fontWeight: 700, color: isError ? "var(--down)" : "var(--amber)" }}>
          {isError
            ? "AUTO-UPDATE FAILED"
            : `UPDATE v${updater.availableVersion ?? "NEW"}`}
        </span>
        <button
          type="button"
          className="kbtn mini"
          style={{ padding: "0 5px", lineHeight: "14px", cursor: "pointer" }}
          onClick={dismissUpdaterBanner}
          aria-label="Dismiss update notification"
        >
          ×
        </button>
      </div>

      <div style={{ padding: "8px 10px", display: "flex", flexDirection: "column", gap: 6 }}>
        {isError ? (
          <div style={{ color: "var(--text-2)", fontSize: "10.5px", wordBreak: "break-word" }}>
            {updater.error || "Unable to verify update package."}
          </div>
        ) : notes.length > 0 ? (
          <ul
            style={{
              margin: 0,
              paddingLeft: 14,
              color: "var(--text-2)",
              fontSize: "10.5px",
              lineHeight: 1.4,
            }}
          >
            {notes.map((line, i) => (
              <li key={i}>{line}</li>
            ))}
          </ul>
        ) : (
          <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
            Signed ORCA Enterprise release v{updater.availableVersion} is ready to install.
          </div>
        )}

        {(isDownloading || isInstalling) && (
          <div
            style={{
              height: 4,
              width: "100%",
              background: "var(--line-2)",
              overflow: "hidden",
            }}
          >
            <div
              style={{
                height: "100%",
                width: `${isInstalling ? 100 : pct}%`,
                background: isInstalling ? "var(--up)" : "var(--amber)",
                transition: "width 120ms linear",
              }}
            />
          </div>
        )}

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
          <span style={{ color: "var(--muted)", fontSize: "10px" }}>
            {isDownloading
              ? `Downloading… ${pct}%`
              : isInstalling
                ? "Installing & restarting…"
                : `Current: v${updater.currentVersion}`}
          </span>
          {!isDownloading && !isInstalling && (
            <button
              type="button"
              className="kbtn mini amber"
              style={{ cursor: "pointer" }}
              onClick={() => {
                if (isError) {
                  void checkForUpdates({ silent: false });
                } else {
                  void downloadAndInstallUpdate();
                }
              }}
            >
              {isError ? "RETRY" : "UPDATE & RESTART"}
            </button>
          )}
        </div>
      </div>
    </aside>
  );
}
