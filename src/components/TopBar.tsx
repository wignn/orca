import { useEffect, useRef, useState, type FormEvent } from "react";
import type { AnalyticsSubmit } from "../lib/private-analytics-dev";
import { post } from "../lib/api";
import { loadOverview, selectSymbol, selectTf } from "../lib/data";
import { getState, setState, useStore } from "../lib/store";
import { age, short } from "../lib/format";
import { viewNavigation } from "../lib/view-navigation";
import { playTerminalSound, getAudioConfig, setAudioConfig } from "../lib/audio";
import { setThemePreference } from "../lib/theme";


export function useNow(ms = 1000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(id);
  }, [ms]);
  return now;
}

/** Open-water arc and horizon: ORCA Enterprise brand mark. */
export function BrandMark() {
  return (
    <svg className="brand-svg" viewBox="0 0 64 64" width="22" height="22" aria-hidden="true">
      <path d="M 10 33 C 15 18, 30 9, 47 17" fill="none" stroke="var(--amber)" strokeWidth="5" strokeLinecap="round" />
      <path d="M 10 39 C 25 29, 36 49, 54 32" fill="none" stroke="var(--text)" strokeWidth="5" strokeLinecap="round" />
      <circle cx="48" cy="17" r="3" fill="var(--amber)" />
    </svg>
  );
}

const PLACEHOLDER = "SYMBOL · HELP · LOGIN";

const KNOWN_ALIASES: Record<string, string> = {
  XAU: "XAUUSD",
  XAUU: "XAUUSD",
  XAUUSD: "XAUUSD",
  GOLD: "XAUUSD",
  EMAS: "XAUUSD",
  BTC: "BTCUSDT",
  BTCUSDT: "BTCUSDT",
  BTCUSD: "BTCUSD",
  ETH: "ETHUSDT",
  ETHUSDT: "ETHUSDT",
  ETHUSD: "ETHUSD",
  SOL: "SOLUSDT",
  SOLUSDT: "SOLUSDT",
  NAS: "FH_NAS100",
  NAS100: "FH_NAS100",
  NQ: "FH_NAS100",
  USTECH: "FH_NAS100",
  SPX: "FH_SPX500",
  SP500: "FH_SPX500",
  ES: "FH_SPX500",
  OIL: "XTIUSD",
  CRUDE: "XTIUSD",
  WTI: "XTIUSD",
  USOIL: "XTIUSD",
  UKOIL: "XBRUSD",
  BRENT: "XBRUSD",
  NATGAS: "NAT.GAS",
  EUR: "EURUSD",
  EURUSD: "EURUSD",
  JPY: "USDJPY",
  USDJPY: "USDJPY",
  GBP: "GBPUSD",
  GBPUSD: "GBPUSD",
  DXY: "DXY",
};

export function findSymbol(raw: string, symbols: string[] = []): string | null {
  const clean = raw.trim().toUpperCase().replace(/[\/\-\s_]/g, "");
  if (!clean) return null;

  if (KNOWN_ALIASES[clean] && symbols.includes(KNOWN_ALIASES[clean])) return KNOWN_ALIASES[clean];

  // Direct exact match in symbol list
  const direct = symbols.find((s) => s.toUpperCase().replace(/[\/\-\s_]/g, "") === clean);
  if (direct) return direct;

  // 3. Match with USDT suffix
  const withUsdt = symbols.find((s) => s.toUpperCase().replace(/[\/\-\s_]/g, "") === clean + "USDT");
  if (withUsdt) return withUsdt;

  // 4. Match with USD suffix
  const withUsd = symbols.find((s) => s.toUpperCase().replace(/[\/\-\s_]/g, "") === clean + "USD");
  if (withUsd) return withUsd;

  return null;
}

export function CommandBar({ submitAnalytics }: { submitAnalytics?: AnalyticsSubmit }) {
  const symbol = useStore((s) => s.symbol);
  const ov = useStore((s) => s.ov);
  const hint = useStore((s) => s.cmdHint);
  const auth = useStore((s) => s.auth);
  const [avatarFailed, setAvatarFailed] = useState(false);
  const [query, setQuery] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const profile = auth.user;
  const profileLabel = profile?.name || profile?.email || "Account";
  const avatarUrl = profile?.avatarUrl;
  const safeAvatar = avatarUrl && /^https:\/\//i.test(avatarUrl) ? avatarUrl : null;

  const flash = (txt: string) => {
    setState({ cmdHint: txt });
    setTimeout(() => setState({ cmdHint: null }), 2500);
  };

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const raw = (input.current?.value || "").trim().toUpperCase();
    if (input.current) input.current.value = "";
    setQuery("");
    if (!raw) return;
    playTerminalSound("click");

    const syms: string[] = ov?.settings?.symbols || [];
    if (submitAnalytics && /^(SCAN|CORR)(\s|$)/.test(raw)) {
      const result = await submitAnalytics(raw);
      if (result.handled) {
        if (result.error) flash(result.error);
        return;
      }
    }
    const sym = findSymbol(raw, syms);
    const tfm = ({ "1M": "1", "5M": "5", "15M": "15", "1H": "60", "4H": "240" } as Record<string, string>)[raw];
    const views: Partial<Record<string, (typeof viewNavigation)[number]["id"]>> = {
      EVAL: "eval",
      HEAT: "heatmap",
      MAP: "macromaps",
      MAPS: "macromaps",
      GEO: "macromaps",
      GEOINT: "macromaps",
      VALID: "macromaps",
      VAL: "macromaps",
      VESSEL: "macromaps",
      VESSELS: "macromaps",
      NEWS: "news",
      N: "news",
      TRADES: "trades",
      LOG: "log",
      SET: "settings",
      SETTINGS: "settings",
      CONFIG: "settings",
      PREF: "settings",
    };
    const targetView = viewNavigation.find((entry) => entry.command === raw)?.id ?? views[raw];

    if (sym) return selectSymbol(sym);
    if (tfm) return selectTf(tfm);
    if (targetView) return setState({ view: targetView });
    if (raw === "DARK") { setThemePreference("dark"); flash("THEME: DARK"); return; }
    if (raw === "LIGHT") { setThemePreference("light"); flash("THEME: LIGHT"); return; }
    if (raw === "THEME AUTO" || raw === "SYSTEM") { setThemePreference("system"); flash("THEME: SYSTEM"); return; }
    if (raw === "KEYS" || raw === "LOGIN") return setState({ modal: { kind: "keys" } });
    if (raw === "HELP" || raw === "?") return setState({ modal: { kind: "help" } });
    if (raw === "UNIV" || raw === "SYMBOLS") return setState({ modal: { kind: "universe" } });
    flash(`UNKNOWN COMMAND "${raw}" · TYPE HELP`);
  };



  return (
    <header className="cmdbar">
      <div className="brand" title="ORCA Enterprise Terminal · Institutional Trading & AI Quant">
        <BrandMark />
        <span className="brand-name">
          ORCA <i>ENTERPRISE</i>
        </span>
      </div>
      <form className="cmd" autoComplete="off" onSubmit={onSubmit}>
        <span className="cmd-sec">{symbol ?? "—"}</span>
        <input id="cmd" ref={input} value={query} onChange={(event) => setQuery(event.target.value)} spellCheck={false} placeholder={hint ?? PLACEHOLDER} />
        <button className="go" type="submit">
          GO
        </button>
      </form>
      {query.trim() && <div role="listbox" aria-label="Matching pairs" style={{ position: "absolute", top: "100%", left: "25%", minWidth: 260, zIndex: 30, background: "var(--panel)", border: "1px solid var(--line)", boxShadow: "var(--shadow-elevated)", maxHeight: 240, overflowY: "auto" }}>
        {(ov?.settings?.symbols ?? []).filter((candidate: string) => {
          const q = query.toUpperCase().replace(/[\/\-\s_]/g, "");
          const sym = candidate.toUpperCase().replace(/[\/\-\s_]/g, "");
          return sym.includes(q) || String(ov?.settings?.symbolInfo?.[candidate]?.name ?? "").toUpperCase().includes(query.toUpperCase());
        }).slice(0, 10).map((candidate: string) => <button key={candidate} type="button" role="option" aria-selected={symbol === candidate}
          onClick={() => { setQuery(""); selectSymbol(candidate); }}
          style={{ display: "block", width: "100%", textAlign: "left", padding: "7px 12px", border: 0, borderBottom: "1px solid var(--line-2)", color: "var(--text)", background: "transparent", cursor: "pointer" }}>
          {candidate} <span style={{ color: "var(--muted)" }}>{ov?.settings?.symbolInfo?.[candidate]?.name ?? ""}</span>
        </button>)}
      </div>}
      <div className="cmd-right">
        <button className="kbtn" onClick={() => setState({ modal: { kind: "universe" } })}>
          SYMBOLS
        </button>
        <button className={profile ? "kbtn profile-btn" : "kbtn amber"} title={profileLabel} aria-label={profile ? `Akun ${profileLabel}` : "Login"} onClick={() => setState({ modal: { kind: "keys" } })}>
          {profile ? (
            <>
              {safeAvatar && !avatarFailed ? <img className="profile-avatar" src={safeAvatar} alt="" referrerPolicy="no-referrer" onError={() => setAvatarFailed(true)} /> : <span className="profile-fallback" aria-hidden="true">{profileLabel.slice(0, 1).toUpperCase()}</span>}
              <span className="profile-name">{profile.name || profile.email || "ACCOUNT"}</span>
            </>
          ) : "LOGIN"}
        </button>
      </div>
    </header>
  );
}

export function FKeys() {
  const view = useStore((s) => s.view);

  return (
    <div className="fkeys">
      {viewNavigation.map((k) => (
        <button
          key={k.id}
          aria-keyshortcuts={k.key}
          className={view === k.id ? "on" : ""}
          onClick={() => {
            playTerminalSound("click");
            setState({ view: k.id });
          }}
        >
          <b>{k.key}</b>
          {k.label}
        </button>
      ))}
      <div className="fk-spacer" />
      <div className="venue">MARKET DATA</div>
    </div>
  );
}

export function Alerts() {
  const socket = useStore((s) => s.socket);
  if (!socket.connected && socket.error) {
    return (
      <div className="alert">
        <b>NOTICE:</b> {socket.error} — Live feed unavailable.
      </div>
    );
  }
  return null;
}

export function StatusLine() {
  const socket = useStore((s) => s.socket);
  const creds = useStore((s) => s.credentials);
  const [audioEnabled, setAudioEnabled] = useState(() => getAudioConfig().enabled);

  useEffect(() => {
    const onUpdate = (e: any) => {
      if (typeof e.detail?.enabled === "boolean") {
        setAudioEnabled(e.detail.enabled);
      }
    };
    window.addEventListener("orca-audio-update", onUpdate);
    return () => window.removeEventListener("orca-audio-update", onUpdate);
  }, []);

  return (
    <footer className="statusline">
      <div>
        <span className={`dot ${socket.connected ? "ok" : "warn"}`} />
        WS GATEWAY: <b>{socket.connected ? "CONNECTED" : "DISCONNECTED"}</b>
      </div>

      <div>
        MSGS: <b>{socket.msgs.toLocaleString()}</b>
      </div>
      <div>
        LATENCY: <b>{socket.latencyMs == null ? "—" : `${socket.latencyMs} ms`}</b>
      </div>
      <div style={{ marginLeft: "auto", display: "inline-flex", alignItems: "center", gap: 12 }}>
        <button
          type="button"
          className={`kbtn mini ${audioEnabled ? "on" : ""}`}
          style={{ padding: "0 6px", display: "inline-flex", alignItems: "center", cursor: "pointer", fontSize: "10px" }}
          onClick={() => {
            const next = !audioEnabled;
            setAudioConfig({ enabled: next });
            setAudioEnabled(next);
            if (next) playTerminalSound("click");
          }}
          title="Toggle Terminal Audio Cues"
        >
          {audioEnabled ? "AUDIO ON" : "AUDIO MUTED"}
        </button>
        <span>VERSION: <b>v2.0.1-ENTERPRISE</b></span>
      </div>
    </footer>
  );
}
