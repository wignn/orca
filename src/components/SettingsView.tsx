import { useEffect, useRef, useState } from "react";
import { getAudioConfig, setAudioConfig, playTerminalSound, type AudioConfig } from "../lib/audio";
import { getState, setState, useStore } from "../lib/store";
import { selectTf } from "../lib/data";
import { invoke } from "@tauri-apps/api/core";
import { Monitor, Moon, Sun } from "lucide-react";
import { setDarkSurface, setThemePreference, useTheme, type ThemePreference } from "../lib/theme";
import { AiAgentSettings } from "./AiAgentSettings";
import { dailyChange } from "../lib/daily-change";
import { APP_VERSION } from "../lib/app-version";
import {
  checkForUpdates,
  downloadAndInstallUpdate,
  getUpdaterState,
  subscribeUpdater,
  type AppUpdaterState,
} from "../lib/updater";
import {
  formatDiscordPresence,
  getAlphaPresenceContext,
  getAlphaQuoteSnapshot,
  getDiscordRpcPrefs,
  getDiscordRpcStatus,
  resolveActiveQuote,
  setDiscordRpcPrefs,
  subscribeDiscordRpcPrefs,
  subscribeDiscordRpcStatus,
  syncDiscordPresence,
  type DiscordRpcPrefs,
  type DiscordRpcStatus,
} from "../lib/discord-rpc";
import {
  SUPPORTED_LANGUAGES,
  detectUserLocale,
  getAutoTranslatePreference,
  getLocalePreference,
  languageDisplayName,
  setAutoTranslatePreference,
  setLocalePreference,
  subscribeNewsLocalePrefs,
  type DetectedLocale,
} from "../lib/news-reader";

export function SettingsView() {
  const auth = useStore((s) => s.auth);
  const view = useStore((s) => s.view);
  const tf = useStore((s) => s.tf);
  const symbol = useStore((s) => s.symbol);
  const socket = useStore((s) => s.socket);
  const theme = useTheme();
  const [audio, setAudio] = useState<AudioConfig>(() => getAudioConfig());
  const [detachedCount, setDetachedCount] = useState<number>(0);
  const [detectedLocale, setDetectedLocale] = useState<DetectedLocale | null>(null);
  const [localePref, setLocalePrefState] = useState<string>(() => getLocalePreference());
  const [autoTranslate, setAutoTranslateState] = useState<boolean>(() => getAutoTranslatePreference());
  const [detectingIp, setDetectingIp] = useState(false);
  const [discordPrefs, setDiscordPrefsState] = useState<DiscordRpcPrefs>(() => getDiscordRpcPrefs());
  const [discordStatus, setDiscordStatus] = useState<DiscordRpcStatus | null>(null);
  const [refreshingDiscord, setRefreshingDiscord] = useState(false);
  const [updater, setUpdater] = useState<AppUpdaterState>(() => getUpdaterState());
  const discordTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    let active = true;
    void detectUserLocale(false).then((loc) => {
      if (active) setDetectedLocale(loc);
    });
    void getDiscordRpcStatus().then((st) => {
      if (active && st) setDiscordStatus(st);
    });
    const unsubLocale = subscribeNewsLocalePrefs(() => {
      setLocalePrefState(getLocalePreference());
      setAutoTranslateState(getAutoTranslatePreference());
    });
    const unsubDiscordPrefs = subscribeDiscordRpcPrefs(() => {
      setDiscordPrefsState(getDiscordRpcPrefs());
    });
    const unsubDiscordStatus = subscribeDiscordRpcStatus((st) => {
      if (active) setDiscordStatus(st);
    });
    const unsubUpdater = subscribeUpdater((st) => {
      if (active) setUpdater(st);
    });
    return () => {
      active = false;
      unsubLocale();
      unsubDiscordPrefs();
      unsubDiscordStatus();
      unsubUpdater();
      if (discordTimerRef.current) clearTimeout(discordTimerRef.current);
    };
  }, []);

  const scheduleDiscordStatusCheck = () => {
    if (discordTimerRef.current) clearTimeout(discordTimerRef.current);
    discordTimerRef.current = setTimeout(() => {
      discordTimerRef.current = null;
      void getDiscordRpcStatus();
    }, 300);
  };

  useEffect(() => {
    const onUpdate = (e: any) => {
      if (e.detail) setAudio({ ...e.detail });
    };
    window.addEventListener("orca-audio-update", onUpdate);
    return () => window.removeEventListener("orca-audio-update", onUpdate);
  }, []);

  const updateAudio = (patch: Partial<AudioConfig>) => {
    setAudioConfig(patch);
    setAudio(getAudioConfig());
  };

  const togglePitchBlack = () => {
    const next = theme.darkSurface === "pitch-black" ? "obsidian" : "pitch-black";
    setDarkSurface(next);
    playTerminalSound("click");
  };

  const selectTheme = (pref: ThemePreference) => {
    setThemePreference(pref);
    playTerminalSound("click");
  };

  const isLight = theme.resolved === "light";
  const isPitchBlack = theme.darkSurface === "pitch-black";
  const alphaCtx = getAlphaPresenceContext();
  const storeSnap = getState();
  const activeQuote = resolveActiveQuote(
    symbol ?? "BTCUSDT_PERP",
    storeSnap.ticks,
    storeSnap.mon?.rows,
    dailyChange,
  );
  const alphaQuote = view === "eval" ? getAlphaQuoteSnapshot() : null;
  const previewTarget = discordPrefs.enabled
    ? formatDiscordPresence({
        view: view === "eval" ? "eval" : "mon",
        symbol: (view === "eval" ? alphaCtx.symbol : null) ?? symbol ?? "BTCUSDT_PERP",
        tf: (view === "eval" ? alphaCtx.tf : null) ?? tf ?? "5",
        price: alphaQuote?.price ?? activeQuote.price,
        pct24h: alphaQuote?.pct24h ?? activeQuote.pct24h,
        live: alphaQuote?.live ?? socket.connected,
        hideSymbol: discordPrefs.hideSymbol,
      })
    : null;
  const discordPreviewText = !previewTarget
    ? "Off"
    : previewTarget.state
      ? `${previewTarget.details} — ${previewTarget.state}`
      : previewTarget.details;
  const discordStatusBadge = !discordPrefs.enabled || discordStatus?.status === "disabled"
    ? { label: "OFF", cls: "tag flat" }
    : discordStatus?.connected
      ? { label: "CONNECTED", cls: "tag long" }
      : { label: "NOT DETECTED", cls: "tag flat" };
  const themeSubtitle =
    theme.preference === "system"
      ? `Following OS (${theme.systemTheme === "light" ? "Alabaster Ivory" : "Obsidian"})`
      : isLight
        ? "Warm Alabaster Ivory · Burnished Copper"
        : "Obsidian Charcoal · Amber";

  const detachNewWindow = async () => {
    const target = symbol || "BTCUSDT_SPOT";
    try {
      await invoke("detach_chart_window", { symbol: target, title: `Orca Chart — ${target}` });
      setDetachedCount((c) => c + 1);
    } catch (e) {
      console.warn("Detach window error:", e);
    }
  };

  const closeAllDetached = async () => {
    try {
      await invoke("close_all_detached_windows");
      setDetachedCount(0);
    } catch (e) {
      console.warn("Close windows error:", e);
    }
  };

  return (
    <main className="view on" style={{ display: "flex", flexDirection: "column", height: "calc(100vh - 80px)", overflow: "hidden" }}>
      {/* Top Function Bar */}
      <div className="toolbar" style={{ display: "flex", alignItems: "center", gap: 10, paddingBottom: 6 }}>
        <span className="code">SET</span>
        <b>TERMINAL CONFIGURATION & PREFERENCES</b>
        <span className="ph-r" style={{ marginLeft: "auto", fontSize: "11px", color: "var(--muted)" }}>
          FUNCTION: <b>SET &lt;GO&gt;</b> · TABULAR MATRIX
        </span>
      </div>

      {/* Main Two-Column Bloomberg Matrix */}
      <div style={{ flex: 1, overflowY: "auto", padding: "6px 0" }}>
        <div style={{ maxWidth: 1280, margin: "0 auto", display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(100%, 480px), 1fr))", gap: 8 }}>

          {/* COLUMN 1: Audio Feedback & Visuals */}
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>

            <AiAgentSettings />

            {/* 01: Audio Engine */}
            <section className="pnl">
              <div className="ph">
                <span className="code">01</span>AUDIO SYNTHESIZER & ACOUSTICS
                <span className="ph-r">
                  <span className={`tag ${audio.enabled ? "amb" : "flat"}`}>
                    {audio.enabled ? "ACTIVE" : "MUTED"}
                  </span>
                </span>
              </div>
              <div className="pb" style={{ padding: 0 }}>
                <table className="t">
                  <tbody>
                    <tr>
                      <td style={{ width: "42%", padding: "7px 10px" }}>
                        <b>Master Audio Output</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Hardware audio context state</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className={`kbtn ${audio.enabled ? "amber" : ""}`}
                          style={{ minWidth: 90, textAlign: "center", padding: "2px 10px" }}
                          onClick={() => {
                            const next = !audio.enabled;
                            updateAudio({ enabled: next });
                            if (next) playTerminalSound("click");
                          }}
                        >
                          {audio.enabled ? "ENABLED" : "MUTED"}
                        </button>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Master Volume</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Synthesis gain amplifier</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <div style={{ display: "inline-flex", alignItems: "center", gap: 10, width: "100%", maxWidth: 220, justifyContent: "flex-end" }}>
                          <input
                            type="range"
                            min="0"
                            max="1"
                            step="0.05"
                            value={audio.volume}
                            disabled={!audio.enabled}
                            onChange={(e) => updateAudio({ volume: parseFloat(e.target.value) })}
                            style={{ flex: 1, accentColor: "var(--amber)", height: 4, cursor: "pointer" }}
                          />
                          <span className="code" style={{ minWidth: 42, textAlign: "right", padding: "1px 4px" }}>
                            {Math.round(audio.volume * 100)}%
                          </span>
                        </div>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Command Clicks</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Input submission & navigation feedback</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <div style={{ display: "inline-flex", gap: 5 }}>
                          <button type="button" className="kbtn mini" disabled={!audio.enabled} onClick={() => playTerminalSound("click", true)}>
                            AUDIT
                          </button>
                          <button type="button" className={`kbtn mini ${audio.clicks ? "on" : ""}`} disabled={!audio.enabled} onClick={() => updateAudio({ clicks: !audio.clicks })}>
                            {audio.clicks ? "ON" : "OFF"}
                          </button>
                        </div>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Price Tick Pulse</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>High-frequency ping on market trade</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <div style={{ display: "inline-flex", gap: 5 }}>
                          <button type="button" className="kbtn mini" disabled={!audio.enabled} onClick={() => playTerminalSound("tick", true)}>
                            AUDIT
                          </button>
                          <button type="button" className={`kbtn mini ${audio.ticks ? "on" : ""}`} disabled={!audio.enabled} onClick={() => updateAudio({ ticks: !audio.ticks })}>
                            {audio.ticks ? "ON" : "OFF"}
                          </button>
                        </div>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Execution & Alerts</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Order fill & high-volatility chime</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <div style={{ display: "inline-flex", gap: 5 }}>
                          <button type="button" className="kbtn mini" disabled={!audio.enabled} onClick={() => playTerminalSound("alert", true)}>
                            AUDIT
                          </button>
                          <button type="button" className={`kbtn mini ${audio.alerts ? "on" : ""}`} disabled={!audio.enabled} onClick={() => updateAudio({ alerts: !audio.alerts })}>
                            {audio.alerts ? "ON" : "OFF"}
                          </button>
                        </div>
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            {/* 02: Visuals & Feeds */}
            <section className="pnl">
              <div className="ph">
                <span className="code">02</span>DISPLAY MATRIX & WORKSPACE
                <span className="ph-r">
                  <span className="tag amb">{isLight ? "LIGHT" : "DARK"}</span>
                </span>
              </div>
              <div className="pb" style={{ padding: 0 }}>
                <table className="t">
                  <tbody>
                    <tr>
                      <td style={{ width: "42%", padding: "7px 10px" }}>
                        <b>Color Theme</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          {themeSubtitle}
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <div className="seg" role="group" aria-label="Color theme" style={{ display: "inline-flex" }}>
                          <button
                            type="button"
                            className={theme.preference === "dark" ? "on" : ""}
                            aria-pressed={theme.preference === "dark"}
                            onClick={() => selectTheme("dark")}
                            style={{ display: "inline-flex", alignItems: "center", gap: 4, height: "auto", padding: "3px 9px", fontSize: "10.5px" }}
                          >
                            <Moon size={11} aria-hidden="true" /> DARK
                          </button>
                          <button
                            type="button"
                            className={theme.preference === "light" ? "on" : ""}
                            aria-pressed={theme.preference === "light"}
                            onClick={() => selectTheme("light")}
                            style={{ display: "inline-flex", alignItems: "center", gap: 4, height: "auto", padding: "3px 9px", fontSize: "10.5px" }}
                          >
                            <Sun size={11} aria-hidden="true" /> LIGHT
                          </button>
                          <button
                            type="button"
                            className={theme.preference === "system" ? "on" : ""}
                            aria-pressed={theme.preference === "system"}
                            onClick={() => selectTheme("system")}
                            style={{ display: "inline-flex", alignItems: "center", gap: 4, height: "auto", padding: "3px 9px", fontSize: "10.5px" }}
                          >
                            <Monitor size={11} aria-hidden="true" /> SYSTEM ({theme.systemTheme.toUpperCase()})
                          </button>
                        </div>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ width: "42%", padding: "7px 10px" }}>
                        <b>Dark Surface</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          {isLight ? "Pure black vs obsidian surface (Dark mode only)" : "Pure black vs obsidian surface"}
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          disabled={isLight}
                          className={`kbtn ${!isLight && isPitchBlack ? "amber" : ""}`}
                          style={{ padding: "2px 10px", opacity: isLight ? 0.45 : 1, cursor: isLight ? "not-allowed" : "pointer" }}
                          onClick={togglePitchBlack}
                        >
                          {isPitchBlack ? "PITCH BLACK (#000000)" : "OBSIDIAN (#08090B)"}
                        </button>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Default Timeframe</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Resolution for initial chart load</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <div className="seg">
                          {(["1", "5", "15", "60", "240"] as const).map((r) => (
                            <button
                              key={r}
                              type="button"
                              className={`kbtn ${tf === r ? "on" : ""}`}
                              style={{ fontSize: "10px", padding: "1px 6px" }}
                              onClick={() => selectTf(r)}
                            >
                              {r === "60" ? "1H" : r === "240" ? "4H" : `${r}M`}
                            </button>
                          ))}
                        </div>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Universe Catalog</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Multi-asset instruments universe</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className="kbtn"
                          style={{ padding: "2px 10px" }}
                          onClick={() => setState({ modal: { kind: "universe" } })}
                        >
                          CONFIGURE UNIV ▾
                        </button>
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

          </div>

          {/* COLUMN 2: Multi-Window Detach & System Telemetry */}
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>

            {/* 03: Multi-Monitor Engine */}
            <section className="pnl">
              <div className="ph">
                <span className="code">03</span>MULTI-MONITOR DETACH ENGINE
                <span className="ph-r">
                  WINDOWS: <b>{detachedCount}</b>
                </span>
              </div>
              <div className="pb" style={{ padding: 0 }}>
                <table className="t">
                  <tbody>
                    <tr>
                      <td style={{ width: "42%", padding: "7px 10px" }}>
                        <b>Active Instrument</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Target for next pop-out window</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <span className="code" style={{ color: "var(--amber)", fontWeight: 700, fontSize: "12px", padding: "2px 6px" }}>
                          {symbol ?? "BTCUSDT_SPOT"}
                        </span>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Spawn Detached Window</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Create independent chart on 2nd monitor</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className="kbtn amber"
                          style={{ padding: "3px 10px", fontWeight: 600 }}
                          onClick={detachNewWindow}
                        >
                          + DETACH NEW WINDOW
                        </button>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Window Management</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Close all secondary pop-out windows</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className="kbtn"
                          style={{ padding: "2px 10px" }}
                          onClick={closeAllDetached}
                        >
                          CLOSE ALL DETACHED
                        </button>
                      </td>
                    </tr>
                    <tr>
                      <td colSpan={2} style={{ padding: "8px 10px", color: "var(--text-2)", fontSize: "10.5px", lineHeight: "1.4" }}>
                        • Each detached window runs an independent canvas with attached L2 Order Book & Trade Tape.
                        <br />
                        • Click <b>⧉ DETACH</b> in the chart toolbar anytime to spawn additional monitors.
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            {/* 04: System Diagnostics */}
            <section className="pnl">
              <div className="ph">
                <span className="code">04</span>GATEWAY & SYSTEM TELEMETRY
                <span className="ph-r">
                  <span className={`tag ${socket.connected ? "long" : "err"}`}>
                    {socket.connected ? "ONLINE" : "OFFLINE"}
                  </span>
                </span>
              </div>
              <div className="pb" style={{ padding: 0 }}>
                <table className="t">
                  <tbody>
                    <tr>
                      <td style={{ width: "42%", padding: "6px 10px", color: "var(--text-2)" }}>Trader Account</td>
                      <td className="r" style={{ padding: "6px 10px" }}>
                        <b>{auth.user?.name || auth.user?.email || "LOCAL USER"}</b>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "6px 10px", color: "var(--text-2)" }}>WebSocket Gateway</td>
                      <td className="r" style={{ padding: "6px 10px" }}>
                        <span style={{ color: socket.connected ? "var(--up)" : "var(--down)", fontWeight: 600 }}>
                          {socket.connected ? "CONNECTED (TLS)" : "DISCONNECTED"}
                        </span>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "6px 10px", color: "var(--text-2)" }}>Messages Ingested</td>
                      <td className="r" style={{ padding: "6px 10px" }}>
                        <b className="code" style={{ padding: "0 4px" }}>{socket.msgs.toLocaleString()}</b>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "6px 10px", color: "var(--text-2)" }}>Gateway Latency</td>
                      <td className="r" style={{ padding: "6px 10px" }}>
                        <b>{socket.latencyMs != null ? `${socket.latencyMs} ms` : "—"}</b>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "6px 10px", color: "var(--text-2)" }}>Desktop Runtime</td>
                      <td className="r" style={{ padding: "6px 10px" }}>
                        <b>v{APP_VERSION}-ENTERPRISE (Tauri v2 + Rust)</b>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "6px 10px", color: "var(--text-2)" }}>
                        Auto-Update
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          {updater.status === "checking"
                            ? "Checking for updates…"
                            : updater.status === "available"
                              ? `Update v${updater.availableVersion ?? ""} available`
                              : updater.status === "downloading"
                                ? `Downloading update (${updater.progressPercent ?? 0}%)…`
                                : updater.status === "downloaded"
                                  ? `v${updater.availableVersion ?? ""} downloaded, ready to install`
                                  : updater.status === "installing"
                                    ? `Installing v${updater.availableVersion ?? ""}…`
                                    : updater.status === "up-to-date"
                                      ? "Up to date"
                                      : updater.status === "error"
                                        ? (updater.error || "Update check failed")
                                        : "Signed GitHub Releases auto-updater"}
                        </div>
                      </td>
                      <td className="r" style={{ padding: "6px 10px" }}>
                        {updater.status === "available" || updater.status === "downloaded" ? (
                          <button
                            type="button"
                            className="kbtn mini amber"
                            onClick={() => void downloadAndInstallUpdate()}
                          >
                            INSTALL v{updater.availableVersion ?? "NEW"}
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="kbtn mini"
                            disabled={
                              updater.status === "checking" ||
                              updater.status === "downloading" ||
                              updater.status === "installing"
                            }
                            onClick={() => void checkForUpdates({ silent: false })}
                          >
                            {updater.status === "downloading"
                              ? `UPDATING ${updater.progressPercent ?? 0}%`
                              : updater.status === "installing"
                                ? "INSTALLING…"
                                : updater.status === "checking"
                                  ? "CHECKING…"
                                  : "CHECK UPDATES"}
                          </button>
                        )}
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "6px 10px", color: "var(--text-2)" }}>Primary Host</td>
                      <td className="r" style={{ padding: "6px 10px", color: "var(--amber)" }}>
                        api-engine.wign.dev
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            {/* 05: News Reader & Region Localization */}
            <section className="pnl">
              <div className="ph">
                <span className="code">05</span>NEWS READER & REGION LOCALIZATION
                <span className="ph-r">
                  <span className="tag amb">
                    {detectedLocale ? `${detectedLocale.countryCode} · ${languageDisplayName(localePref === "auto" ? detectedLocale.languageCode : localePref)}` : "IP AUTO"}
                  </span>
                </span>
              </div>
              <div className="pb" style={{ padding: 0 }}>
                <table className="t">
                  <tbody>
                    <tr>
                      <td style={{ width: "42%", padding: "7px 10px" }}>
                        <b>Detected Region & IP Timezone</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          {detectedLocale
                            ? `${[detectedLocale.city, detectedLocale.region, detectedLocale.countryName].filter(Boolean).join(", ")} · ${detectedLocale.timezone}`
                            : "Detecting location via IP geolocation…"}
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className="kbtn mini"
                          disabled={detectingIp}
                          onClick={async () => {
                            setDetectingIp(true);
                            try {
                              const next = await detectUserLocale(true);
                              setDetectedLocale(next);
                            } finally {
                              setDetectingIp(false);
                            }
                          }}
                        >
                          {detectingIp ? "DETECTING…" : "DETECT IP"}
                        </button>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Translation Language</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          Target language when reading articles
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <select
                          aria-label="Default news translation language"
                          value={localePref}
                          onChange={(e) => {
                            setLocalePreference(e.target.value);
                            setLocalePrefState(e.target.value);
                          }}
                          style={{
                            background: "var(--bg)",
                            color: "var(--text)",
                            border: "1px solid var(--line)",
                            padding: "3px 6px",
                            font: "11px var(--mono)",
                            maxWidth: 210,
                          }}
                        >
                          <option value="auto">
                            Auto by IP ({detectedLocale?.countryCode || "SYS"} · {languageDisplayName(detectedLocale?.languageCode || "en")})
                          </option>
                          {SUPPORTED_LANGUAGES.map((lang) => (
                            <option key={lang.code} value={lang.code}>
                              {lang.nativeName} ({lang.code})
                            </option>
                          ))}
                        </select>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Auto-Translate on Open</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          Translate article headlines & body automatically
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className={`kbtn mini ${autoTranslate ? "on" : ""}`}
                          onClick={() => {
                            const next = !autoTranslate;
                            setAutoTranslatePreference(next);
                            setAutoTranslateState(next);
                          }}
                        >
                          {autoTranslate ? "ON" : "OFF"}
                        </button>
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            {/* 06: Discord Rich Presence */}
            <section className="pnl">
              <div className="ph">
                <span className="code">06</span>DISCORD RICH PRESENCE
                <span className="ph-r">
                  <span className={discordStatusBadge.cls}>{discordStatusBadge.label}</span>
                </span>
              </div>
              <div className="pb" style={{ padding: 0 }}>
                <table className="t">
                  <tbody>
                    <tr>
                      <td style={{ width: "54%", padding: "7px 10px" }}>
                        <b>Enable Discord RPC</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          Show active workspace on Discord profile
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className={`kbtn mini ${discordPrefs.enabled ? "on" : ""}`}
                          onClick={() => {
                            const next = !discordPrefs.enabled;
                            setDiscordRpcPrefs({ enabled: next });
                            playTerminalSound("click");
                            scheduleDiscordStatusCheck();
                          }}
                        >
                          {discordPrefs.enabled ? "ON" : "OFF"}
                        </button>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Hide Active Symbol</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>
                          Display workspace name only
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          disabled={!discordPrefs.enabled}
                          className={`kbtn mini ${discordPrefs.hideSymbol ? "on" : ""}`}
                          onClick={() => {
                            setDiscordRpcPrefs({ hideSymbol: !discordPrefs.hideSymbol });
                            playTerminalSound("click");
                            scheduleDiscordStatusCheck();
                          }}
                        >
                          {discordPrefs.hideSymbol ? "ON" : "OFF"}
                        </button>
                      </td>
                    </tr>
                    <tr>
                      <td style={{ padding: "7px 10px" }}>
                        <b>Presence Preview</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px", fontFamily: "var(--mono)" }}>
                          {discordPreviewText}
                        </div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className="kbtn mini"
                          disabled={refreshingDiscord}
                          onClick={async () => {
                            setRefreshingDiscord(true);
                            try {
                              const st = getState();
                              const quote = resolveActiveQuote(st.symbol, st.ticks, st.mon?.rows, dailyChange);
                              await syncDiscordPresence(
                                {
                                  view: st.view,
                                  symbol: st.symbol,
                                  tf: st.tf,
                                  price: quote.price,
                                  pct24h: quote.pct24h,
                                  live: st.socket.connected,
                                },
                                true,
                              );
                              await new Promise((resolve) => setTimeout(resolve, 250));
                              const latest = await getDiscordRpcStatus();
                              if (latest) setDiscordStatus(latest);
                            } finally {
                              setRefreshingDiscord(false);
                            }
                          }}
                        >
                          {refreshingDiscord ? "CHECKING…" : "REFRESH"}
                        </button>
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

          </div>

        </div>
      </div>
    </main>
  );
}
