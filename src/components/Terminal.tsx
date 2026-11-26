import { lazy, Suspense, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  connectSocket,
  loadMarket,
  loadOrderbook,
  loadMonitor,
  loadNews,
  loadOverview,
} from "../lib/data";
import { setState, useStore, type AuthProfile } from "../lib/store";
import { Alerts, CommandBar, FKeys, StatusLine } from "./TopBar";
import { MonitorView } from "./Monitor";
import { LogView, NewsView, TradesView } from "./Views";
const AlphaWorkspace = lazy(() => import("./AlphaWorkspace").then((module) => ({ default: module.AlphaWorkspace })));
const MarketHeatmapView = lazy(() => import("../alpha/components/heatmap/MarketHeatmapView").then((module) => ({ default: module.MarketHeatmapView })));
const MacroMapsView = lazy(() => import("../alpha/components/macromaps/MacroMapsView").then((module) => ({ default: module.MacroMapsView })));
import { F8Workspace } from "./F8Workspace";
import { Modals } from "./Modals";
import { Tip } from "./Tip";

function every(ms: number, fn: () => Promise<unknown>) {
  const id = setInterval(() => {
    if (!document.hidden) fn().catch(() => {});
  }, ms);
  return () => clearInterval(id);
}

export default function Terminal() {
  const view = useStore((s) => s.view);
  const ready = useStore((s) => !!s.ov);
  const auth = useStore((s) => s.auth);

  useEffect(() => {
    let stop: (() => void)[] = [];
    let cancelled = false;
    (async () => {
      try {
        const user = await invoke<AuthProfile | null>("auth_status");
        if (cancelled) return;
        setState({ auth: { checked: true, user } });
        if (!user) return;
      } catch {
        if (!cancelled) setState({ auth: { checked: true, user: null } });
        return;
      }
      await loadOverview().catch(() => {});
      if (cancelled) return;
      await Promise.all([
        loadMonitor(),
        loadMarket(),
        loadNews(),
      ].map((p) => p.catch(() => {})));

      stop = [
        connectSocket(),
        every(10_000, loadOverview),
        every(5_000, loadMonitor),
        every(10_000, loadMarket),
        every(3_000, loadOrderbook),
        every(60_000, loadNews),
      ];
    })();

    const onKey = (e: KeyboardEvent) => {
      const fk = ({
        F1: "mon",
        F2: "eval",
        F3: "heatmap",
        F4: "macromaps",
        F5: "news",
        F6: "trades",
        F7: "log",
        F8: "valid",
      } as const)[e.key as "F1"];

      if (fk) {
        e.preventDefault();
        setState({ view: fk });
        return;
      }

      const tag = (document.activeElement as HTMLElement | null)?.tagName || "";
      if (
        (e.key === "/" || e.key === "`") &&
        !/INPUT|SELECT|TEXTAREA/.test(tag) &&
        !document.querySelector("dialog[open]")
      ) {
        e.preventDefault();
        (document.getElementById("cmd") as HTMLInputElement | null)?.focus();
      }
    };

    document.addEventListener("keydown", onKey);
    return () => {
      cancelled = true;
      stop.forEach((f) => f());
      document.removeEventListener("keydown", onKey);
    };
  }, []);

  return (
    <>
      <CommandBar />
      <FKeys />
      <Alerts />
      {!auth.checked ? <div className="empty" style={{ paddingTop: "80px" }}>CHECKING SIGN-IN…</div> : !auth.user ? (
        <div className="empty" style={{ paddingTop: "80px" }}>
          Sign in to load market data. <button className="kbtn amber" onClick={() => setState({ modal: { kind: "keys" } })}>SIGN IN WITH GOOGLE</button>
        </div>
      ) : ready || view === "valid" ? (
        <>
          {ready && <MonitorView hidden={view !== "mon"} />}
          {view === "eval" && <Suspense fallback={<div className="empty">Loading ORCA Alpha chart…</div>}><AlphaWorkspace /></Suspense>}
          {view === "heatmap" && <Suspense fallback={<div className="empty">Loading heatmap…</div>}><AlphaWorkspace><MarketHeatmapView onSelectSymbol={() => setState({ view: "eval" })} /></AlphaWorkspace></Suspense>}
          {view === "macromaps" && <Suspense fallback={<div className="empty">Loading macro maps…</div>}><AlphaWorkspace><MacroMapsView onOpenChart={() => setState({ view: "eval" })} /></AlphaWorkspace></Suspense>}
          {view === "valid" && <F8Workspace />}
          {view === "trades" && <TradesView />}
          {view === "news" && <NewsView />}
          {view === "log" && <LogView />}
        </>
      ) : (
        <div className="empty" style={{ paddingTop: "80px" }}>
          INITIALIZING ORCA ENTERPRISE ENGINE TERMINAL…
        </div>
      )}
      <StatusLine />
      <Modals />
      <Tip />
    </>
  );
}
