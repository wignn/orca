import React, { useEffect, useState } from "react";
import "../alpha/theme/theme.css";
import { TerminalWorkspace } from "../alpha/components/layout/TerminalWorkspace";
import { createTauriApi } from "../alpha/services/tauri-bridge";

export function AlphaWorkspace({ children }: { children?: React.ReactNode }): React.JSX.Element {
  const [ready, setReady] = useState(() => Boolean(typeof window !== "undefined" && window.api));

  useEffect(() => {
    let active = true;
    if (typeof window !== "undefined" && !window.api) {
      createTauriApi()
        .then((api) => {
          if (active) {
            window.api = api;
            setReady(true);
          }
        })
        .catch((err) => {
          console.error("[AlphaWorkspace] Failed to initialize Tauri API bridge:", err);
          if (active) setReady(true);
        });
    }
    return () => {
      active = false;
    };
  }, []);

  if (!ready) {
    return (
      <div className="view on orca-alpha-root" style={{ display: "grid", placeItems: "center", color: "#838896" }}>
        INITIALIZING ORCA ALPHA TERMINAL…
      </div>
    );
  }

  return (
    <div className="view on orca-alpha-root">
      {children ?? <TerminalWorkspace />}
    </div>
  );
}

export default AlphaWorkspace;
