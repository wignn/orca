import React, { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { useStore } from "../lib/store";

export function TitleBar(): React.JSX.Element | null {
  const [isMaximized, setIsMaximized] = useState(false);
  const toggling = useRef(false);
  const isTauri = typeof window !== "undefined" && Boolean((window as any).__TAURI_INTERNALS__);
  const symbol = useStore((s) => s.symbol);

  useEffect(() => {
    if (!isTauri) return;
    let unlisten: (() => void) | undefined;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const win = getCurrentWindow();
    const syncMaximized = () => {
      void win.isMaximized().then((value) => {
        if (!disposed && !toggling.current) setIsMaximized(value);
      }).catch(() => {});
    };

    syncMaximized();

    win.onResized(() => {
      clearTimeout(timer);
      timer = setTimeout(syncMaximized, 80);
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    }).catch(() => {});

    return () => {
      disposed = true;
      clearTimeout(timer);
      unlisten?.();
    };
  }, [isTauri]);

  const handleMinimize = async () => {
    try {
      if (isTauri) {
        await getCurrentWindow().minimize();
      }
    } catch (e) {
      console.error("Minimize error:", e);
    }
  };

  const handleToggleMaximize = async () => {
    if (!isTauri || toggling.current) return;
    toggling.current = true;
    try {
      const win = getCurrentWindow();
      await win.toggleMaximize();
      setIsMaximized(await win.isMaximized());
    } catch (e) {
      console.error("Maximize error:", e);
    } finally {
      toggling.current = false;
    }
  };

  const handleClose = async () => {
    try {
      if (isTauri) {
        if ((window as any).api?.system?.closeApp) {
          await (window as any).api.system.closeApp();
          return;
        }
        try {
          await invoke("app_exit");
          return;
        } catch {}
        try {
          await getCurrentWindow().destroy();
          return;
        } catch {}
        await getCurrentWindow().close();
      }
    } catch (e) {
      console.error("Close error:", e);
      try {
        await invoke("app_exit");
      } catch {}
    }
  };

  if (!isTauri) {
    return null;
  }

  return (
    <div className="orca-titlebar" data-tauri-drag-region>
      <div className="orca-titlebar-left" data-tauri-drag-region="deep">
        <span className="orca-titlebar-tag">ORCA</span>
        <span className="orca-titlebar-title">
          ENTERPRISE {symbol ? `· ${symbol}` : ""}
        </span>
      </div>

      <div className="orca-titlebar-center" data-tauri-drag-region />

      <div className="orca-titlebar-controls" data-tauri-drag-region="false">
        <button
          type="button"
          className="orca-titlebar-btn"
          onClick={handleMinimize}
          title="Minimize"
          aria-label="Minimize"
        >
          <svg width="10" height="1" viewBox="0 0 10 1">
            <rect width="10" height="1" fill="currentColor" />
          </svg>
        </button>

        <button
          type="button"
          className="orca-titlebar-btn"
          onClick={handleToggleMaximize}
          title={isMaximized ? "Restore" : "Maximize"}
          aria-label={isMaximized ? "Restore" : "Maximize"}
        >
          {isMaximized ? (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
              <path d="M2.5 1.5H8.5V7.5" stroke="currentColor" strokeWidth="1" />
              <rect x="1.5" y="2.5" width="6" height="6" stroke="currentColor" strokeWidth="1" fill="none" />
            </svg>
          ) : (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
              <rect x="1" y="1" width="8" height="8" stroke="currentColor" strokeWidth="1" fill="none" />
            </svg>
          )}
        </button>

        <button
          type="button"
          className="orca-titlebar-btn orca-titlebar-close"
          onClick={handleClose}
          title="Close"
          aria-label="Close"
        >
          <svg width="10" height="10" viewBox="0 0 10 10">
            <path
              d="M1 1L9 9M9 1L1 9"
              stroke="currentColor"
              strokeWidth="1.2"
              strokeLinecap="round"
            />
          </svg>
        </button>
      </div>
    </div>
  );
}

export default TitleBar;
