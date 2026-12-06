import { lazy, Suspense, useEffect, useRef, useState } from "react";
import type { PrivateAnalyticsCommand } from "../lib/private-analytics-dev";
import { invoke } from "@tauri-apps/api/core";
import {
  connectSocket,
  loadMarket,
  loadOrderbook,
  loadMonitor,
  loadNews,
  loadOverview,
} from "../lib/data";
import { getState, setState, useStore, type AuthProfile } from "../lib/store";
import { viewNavigation } from "../lib/view-navigation";
import { Alerts, CommandBar, FKeys, StatusLine } from "./TopBar";
import { UpdateBanner } from "./UpdateBanner";
import { resolveActiveQuote, subscribeDiscordRpcPrefs, syncDiscordPresence } from "../lib/discord-rpc";
import { dailyChange } from "../lib/daily-change";
import { MonitorView } from "./Monitor";
import { LogView, NewsView, TradesView } from "./Views";
const AlphaWorkspace = lazy(() => import("./AlphaWorkspace").then((module) => ({ default: module.AlphaWorkspace })));
const MarketHeatmapView = lazy(() => import("../alpha/components/heatmap/MarketHeatmapView").then((module) => ({ default: module.MarketHeatmapView })));
import { VesselsWorkspace } from "./VesselsWorkspace";
const SettingsView = lazy(() => import("./SettingsView").then((module) => ({ default: module.SettingsView })));
import { Modals } from "./Modals";
import { Tip } from "./Tip";
import { every } from "../lib/polling";

const PrivateAnalyticsPreview = lazy(() => import("./PrivateAnalyticsPreview"));
const InstrumentInspector = lazy(() => import("./InstrumentInspector"));
const ResearchWorkspace = lazy(() => import("./ResearchWorkspace"));

export default function Terminal() {
  useEffect(() => {
    // Browser credentials are session-only; do not load the agent runtime at startup.
    let active = true;
    if ((window as any).__TAURI_INTERNALS__) {
      void import("../alpha/stores/useAiAgentStore").then(({ useAiAgentStore }) => {
        if (active) void useAiAgentStore.getState().hydrateProviderCredentials();
      });
    }
    const openAiSettings = () => setState({ view: 'settings' });
    window.addEventListener('orca:open-ai-settings', openAiSettings);
    return () => { active = false; window.removeEventListener('orca:open-ai-settings', openAiSettings); };
  }, []);
  const view = useStore((s) => s.view);
  const symbol = useStore((s) => s.symbol);
  const tf = useStore((s) => s.tf);
  const socketConnected = useStore((s) => s.socket.connected);
  const ready = useStore((s) => !!s.ov);
  const auth = useStore((s) => s.auth);
  const inspectorOpen = useStore((s) => s.inspectorOpen);
  const [inspectorLoaded, setInspectorLoaded] = useState(false);
  useEffect(() => { if (inspectorOpen) setInspectorLoaded(true); }, [inspectorOpen]);
  const [analyticsUser, setAnalyticsUser] = useState<AuthProfile | null>(null);
  const [preview, setPreview] = useState<{ command: PrivateAnalyticsCommand; request: number; user: AuthProfile } | null>(null);
  const requestNumber = useRef(0);
  const analyticsEnabled = auth.user !== null && analyticsUser === auth.user;
  const [researchUser, setResearchUser] = useState<AuthProfile | null>(null);
  const researchEnabled = analyticsEnabled && researchUser === auth.user;
  useEffect(() => {
    const user = auth.user;
    if (!user) return;
    let active = true;
    void invoke<boolean>('private_research_enabled').then((enabled) => {
      if (active && enabled === true) setResearchUser(user);
    }).catch(() => {});
    return () => { active = false; };
  }, [auth.user]);

  useEffect(() => {
    if (!auth.user) return;
    const user = auth.user;
    let active = true;
    void invoke<boolean>("private_analytics_enabled").then((enabled) => {
      if (active && enabled === true) setAnalyticsUser(user);
    }).catch(() => {});
    return () => { active = false; requestNumber.current++; };
  }, [auth.user]);

  async function submitAnalytics(raw: string): Promise<{ handled: boolean; error?: string }> {
    const user = auth.user;
    if (!analyticsEnabled || !user) return { handled: false };
    const request = ++requestNumber.current;
    try {
      const { parsePrivateAnalyticsCommand } = await import("../lib/private-analytics-dev");
      const state = getState();
      if (request !== requestNumber.current || state.auth.user !== user) return { handled: true };
      const rows = state.mon?.rows;
      const command = parsePrivateAnalyticsCommand(raw, state.ov?.settings?.symbols ?? [], Array.isArray(rows)
        ? rows.flatMap((row) => typeof row?.symbol === "string" ? [row.symbol] : []) : []);
      if (!command) return { handled: false };
      if ("error" in command) return { handled: true, error: command.error };
      setPreview({ command, request, user });
      return { handled: true };
    } catch {
      if (request !== requestNumber.current || getState().auth.user !== user) return { handled: true };
      return { handled: true, error: "Internal command preview unavailable." };
    }
  }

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
      let lastMonitorSync = Date.now();
      let lastMarketSync = Date.now();
      stop = [
        connectSocket(),
        every(300_000, loadOverview),
        every(5_000, async () => {
          const now = Date.now();
          if (getState().socket.connected && now - lastMonitorSync < 30_000) return;
          lastMonitorSync = now;
          await loadMonitor();
        }),
        every(10_000, async () => {
          const now = Date.now();
          const st = getState();
          const hasBars = Boolean(st.mkt?.bars?.length);
          const isRef = st.mkt?.historySource === "TradingView";
          if (st.socket.connected && hasBars && !isRef && now - lastMarketSync < 60_000) return;
          lastMarketSync = now;
          await loadMarket();
        }, () => getState().view === "mon"),
        every(3_000, loadOrderbook, () => getState().view === "mon"),
        every(60_000, loadNews),
      ];
      void Promise.allSettled([loadMonitor(), loadMarket(), loadOrderbook(), loadNews()]);
    })();

    const onKey = (e: KeyboardEvent) => {
      const fk = viewNavigation.find((entry) => entry.key === e.key);

      if (fk) {
        e.preventDefault();
        setState({ view: fk.id });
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

  const prevViewRef = useRef(view);
  useEffect(() => {
    const prev = prevViewRef.current;
    prevViewRef.current = view;
    if (ready && view === "mon" && prev !== "mon") {
      void loadOrderbook();
      void loadMarket();
    }
  }, [ready, view]);

  useEffect(() => {
    const sync = () => {
      const current = getState();
      const quote = resolveActiveQuote(current.symbol, current.ticks, current.mon?.rows, dailyChange);
      void syncDiscordPresence({
        view: current.view,
        symbol: current.symbol,
        tf: current.tf,
        price: quote.price,
        pct24h: quote.pct24h,
        live: current.socket.connected,
      });
    };
    sync();
    const unsub = subscribeDiscordRpcPrefs(sync);
    const timer = setInterval(() => {
      if (document.hidden) return;
      const currentView = getState().view;
      if (currentView === "mon" || currentView === "eval" || currentView === "research") {
        sync();
      }
    }, 15_000);
    return () => {
      unsub();
      clearInterval(timer);
    };
  }, [view, symbol, tf, socketConnected]);

  return (
    <>
      <CommandBar submitAnalytics={analyticsEnabled ? submitAnalytics : undefined} />
      <FKeys researchEnabled={researchEnabled} />
      <Alerts />
      {!auth.checked ? <div className="empty" style={{ paddingTop: "80px" }}>CHECKING SIGN-IN…</div> : !auth.user ? (
        <div className="empty" style={{ paddingTop: "80px" }}>
          Sign in to load market data. <button className="kbtn amber" onClick={() => setState({ modal: { kind: "keys" } })}>SIGN IN WITH GOOGLE</button>
        </div>
      ) : ready || view === "valid" ? (
        <>
          {ready && <MonitorView hidden={view !== "mon"} submitAnalytics={analyticsEnabled && view === "mon" ? submitAnalytics : undefined} />}
          {view === "eval" && <Suspense fallback={<div className="empty">Loading ORCA Alpha chart…</div>}><AlphaWorkspace /></Suspense>}
          {view === "heatmap" && <Suspense fallback={<div className="empty">Loading heatmap…</div>}><AlphaWorkspace><MarketHeatmapView onSelectSymbol={() => setState({ view: "eval" })} /></AlphaWorkspace></Suspense>}
          {(view === "macromaps" || view === "valid") && <Suspense fallback={<div className="empty">Loading global map…</div>}><VesselsWorkspace /></Suspense>}
          {view === "trades" && <TradesView />}
          {view === "news" && <NewsView />}
          {view === "log" && <LogView />}
          {view === "settings" && <Suspense fallback={<div className="empty">Loading Settings…</div>}><SettingsView /></Suspense>}
          {view === 'research' && (researchEnabled && auth.user ? <Suspense fallback={<div role="status">Loading Research…</div>}><ResearchWorkspace key={auth.user.email} user={auth.user} /></Suspense> : <div className="empty">Private Research is not enabled for this session.</div>)}
        </>
      ) : (
        <div className="empty" style={{ paddingTop: "80px" }}>
          INITIALIZING ORCA ENTERPRISE ENGINE TERMINAL…
        </div>
      )}
      <UpdateBanner />
      <StatusLine />
      <Modals />
      {auth.user && (inspectorOpen || inspectorLoaded) && <Suspense fallback={<div role="status">Loading instrument inspector…</div>}><InstrumentInspector /></Suspense>}
      {PrivateAnalyticsPreview && analyticsEnabled && preview && preview.user === auth.user && (
        <Suspense fallback={<div className="empty" role="status">Loading analytics…</div>}>
          <PrivateAnalyticsPreview key={preview.request} command={preview.command} user={preview.user} onClose={() => {
            setPreview((current) => current?.request === preview.request ? null : current);
          }} />
        </Suspense>
      )}
      <Tip />
    </>
  );
}
