import React, { useEffect, useState } from "react";
import "../alpha/theme/theme.css";
import { TerminalWorkspace } from "../alpha/components/layout/TerminalWorkspace";
import { ensureTauriApi } from "../alpha/services/tauri-bridge";
import { getState, subscribe } from "../lib/store";
import { selectSymbol } from "../lib/data";
import { linkSymbols } from "../lib/linked-symbol";
import { useMarketStore } from "../alpha/stores/useMarketStore";
import { useTabStore } from "../alpha/stores/useTabStore";

export function AlphaWorkspace({ children }: { children?: React.ReactNode }): React.JSX.Element {
  const [ready, setReady] = useState(() => Boolean(typeof window !== "undefined" && window.api));

  useEffect(() => {
    let active = true;
    if (typeof window !== "undefined" && !window.api) {
      ensureTauriApi()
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

  useEffect(() => {
    if (!ready || !window.api) return;
    return linkSymbols({
      read: () => getState().symbol,
      write: selectSymbol,
      subscribe,
    }, {
      read: () => useMarketStore.getState().symbol,
      write: (symbol) => {
        const market = useMarketStore.getState();
        const tabs = useTabStore.getState();
        if (tabs.tabs.find((tab) => tab.id === tabs.activeTabId)?.type === 'chart') tabs.updateActiveTabSymbol(symbol);
        market.setSymbolAndTimeframe(symbol, market.timeframe);
      },
      subscribe: (listener) => useMarketStore.subscribe(listener),
    }, (symbol) => getState().ov?.settings?.symbols?.includes(symbol) === true);
  }, [ready]);

  if (!ready) {
    return (
      <div className="view on orca-alpha-root" style={{ display: "grid", placeItems: "center", color: "var(--text-secondary, var(--muted))" }}>
        INITIALIZING ORCA ALPHA TERMINAL…
      </div>
    );
  }

  return (
    <div className="view on orca-alpha-root">
      <AlphaContextMismatch />
      {children ?? <TerminalWorkspace />}
    </div>
  );
}

function AlphaContextMismatch() {
  const symbol = useMarketStore((state) => state.symbol);
  const [monitorSymbol, setMonitorSymbol] = useState(getState().symbol);
  useEffect(() => subscribe(() => setMonitorSymbol(getState().symbol)), []);
  if (!symbol || !monitorSymbol || symbol === monitorSymbol) return null;
  return <div className="alpha-context-mismatch" role="status">Alpha: {symbol} · Monitor: {monitorSymbol}. Exact instrument is not shared by the current catalogs; no alias was substituted.</div>;
}

export default AlphaWorkspace;
