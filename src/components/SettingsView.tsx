import { useEffect, useState } from "react";
import { getAudioConfig, setAudioConfig, playTerminalSound, type AudioConfig } from "../lib/audio";
import { getState, setState, useStore } from "../lib/store";
import { selectTf } from "../lib/data";
import { invoke } from "@tauri-apps/api/core";
import { AiAgentSettings } from "./AiAgentSettings";

export function SettingsView() {
  const auth = useStore((s) => s.auth);
  const tf = useStore((s) => s.tf);
  const symbol = useStore((s) => s.symbol);
  const socket = useStore((s) => s.socket);
  const [audio, setAudio] = useState<AudioConfig>(() => getAudioConfig());
  const [pitchBlack, setPitchBlack] = useState<boolean>(() => {
    try {
      return localStorage.getItem("orca_pitch_black") === "1";
    } catch {
      return false;
    }
  });
  const [detachedCount, setDetachedCount] = useState<number>(0);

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
    const next = !pitchBlack;
    setPitchBlack(next);
    try {
      localStorage.setItem("orca_pitch_black", next ? "1" : "0");
      if (next) {
        document.documentElement.style.setProperty("--bg", "#000000");
        document.documentElement.style.setProperty("--panel", "#050608");
      } else {
        document.documentElement.style.removeProperty("--bg");
        document.documentElement.style.removeProperty("--panel");
      }
    } catch {}
  };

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
              </div>
              <div className="pb" style={{ padding: 0 }}>
                <table className="t">
                  <tbody>
                    <tr>
                      <td style={{ width: "42%", padding: "7px 10px" }}>
                        <b>Background Matrix</b>
                        <div style={{ color: "var(--text-2)", fontSize: "10.5px" }}>Pure black vs obsidian surface</div>
                      </td>
                      <td className="r" style={{ padding: "7px 10px" }}>
                        <button
                          type="button"
                          className={`kbtn ${pitchBlack ? "amber" : ""}`}
                          style={{ padding: "2px 10px" }}
                          onClick={togglePitchBlack}
                        >
                          {pitchBlack ? "PITCH BLACK (#000000)" : "OBSIDIAN (#08090B)"}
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
                        <b>v2.0.0-ENTERPRISE (Tauri v2 + Rust)</b>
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

          </div>

        </div>
      </div>
    </main>
  );
}
