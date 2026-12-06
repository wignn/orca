import { useEffect, useRef, useState } from "react";
import { dt, fx } from "../lib/format";
import { getState, setState, useStore, type AuthProfile } from "../lib/store";
import { selectSymbol } from "../lib/data";
import { invoke } from "@tauri-apps/api/core";
import { viewNavigation } from "../lib/view-navigation";
import { NewsReaderModal } from "./NewsReaderModal";

function Dialog({ className, children }: { className?: string; children: React.ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current!;
    d.showModal();
    const onClose = () => setState({ modal: null });
    d.addEventListener("close", onClose);
    return () => d.removeEventListener("close", onClose);
  }, []);
  return (
    <dialog
      ref={ref}
      className={className}
      onClick={(e) => e.target === ref.current && ref.current?.close()}
    >
      <form method="dialog">
        <button className="kbtn close" aria-label="Close">
          ESC ✕
        </button>
      </form>
      {children}
    </dialog>
  );
}

const J = ({ x }: { x: unknown }) => (
  <pre className="code">{JSON.stringify(x, null, 2) ?? "—"}</pre>
);

export function Modals() {
  const modal = useStore((s) => s.modal);
  if (!modal) return null;
  if (modal.kind === "decision") return <DecisionModal d={modal.data} />;
  if (modal.kind === "state") return <StateModal data={modal.data} />;
  if (modal.kind === "keys") return <KeysModal />;
  if (modal.kind === "help") return <HelpModal />;
  if (modal.kind === "universe") return <UniverseModal />;
  if (modal.kind === "news-reader" && modal.data) return <NewsReaderModal article={modal.data} />;
  return null;
}

function DecisionModal({ d }: { d: any }) {
  return (
    <Dialog>
      <div className="ph">
        <span className="code">DEC</span>Decision #{d.id} · {d.symbol} · {dt(d.ts)}
      </div>
      <p style={{ margin: "8px 10px", color: "var(--text-2)" }}>
        Request ID: <code>{d.request_id}</code> · Latency: <b>{fx(d.latency_ms, 1)} ms</b>
      </p>
      <div className="mgrid" style={{ margin: "10px" }}>
        <div>
          <h3>Probabilities & Neural Outputs</h3>
          <J x={d.answers_json} />
        </div>
        <div>
          <h3>Policy Decision Vector</h3>
          <J x={d.decision_json} />
        </div>
      </div>
    </Dialog>
  );
}

function StateModal({ data }: { data: any }) {
  return (
    <Dialog>
      <div className="ph">
        <span className="code">STATE</span>ORCA Neural Feature State
      </div>
      <p style={{ margin: "8px 10px", color: "var(--text-2)" }}>
        High-dimensional tensor representation sent to the inference engine.
      </p>
      <div style={{ margin: "10px" }}>
        {data ? <J x={data} /> : <div className="empty">Feature state unavailable.</div>}
      </div>
    </Dialog>
  );
}

function HelpModal() {
  const rows: [string, string][] = [
    ["BTC · ETH · SOL · XAU · NAS100", "Switch chart, model signal, and book to target symbol"],
    ["1M · 5M · 15M · 1H · 4H", "Change candle resolution"],
    [viewNavigation.map(({ command }) => command).join(" · "), "Navigate views (F1–F7)"],
    ["LOGIN", "Sign in with Google to ORCA Enterprise"],
    ["UNIV / SYMBOLS", "Choose active multi-asset universe"],
    ["DARK · LIGHT · SYSTEM", "Switch terminal color theme"],
    ["/", "Focus command prompt from anywhere"],
    ["ESC", "Close any open dialog or modal"],
  ];

  return (
    <Dialog className="keys">
      <div className="ph">
        <span className="code">HELP</span>ORCA Enterprise Terminal Commands
      </div>
      <table className="t" style={{ marginTop: "8px" }}>
        <tbody>
          {rows.map(([k, v]) => (
            <tr key={k}>
              <td className="amb" style={{ width: "220px" }}>
                {k}
              </td>
              <td className="wrap">{v}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Dialog>
  );
}

function KeysModal() {
  const [user, setUser] = useState<AuthProfile | null>(null);
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    invoke<AuthProfile | null>("auth_status").then(setUser).catch(() => {});
  }, []);

  const login = async () => {
    setBusy(true); setMsg("");
    try {
      const email = await invoke<string>("google_login");
      setUser({ name: null, email, avatarUrl: null });
      setMsg("Signed in. Reloading market feeds…");
      window.location.reload();
    } catch (error) { setMsg(String(error)); }
    finally { setBusy(false); }
  };
  const logout = async () => {
    setBusy(true); setMsg("");
    try { await invoke("save_credentials", { content: "" }); setUser(null); window.location.reload(); }
    catch (error) { setMsg(String(error)); setBusy(false); }
  };

  return (
    <Dialog className="keys">
      <div className="ph">
        <span className="code">LOGIN</span>ORCA Enterprise Account
      </div>
      <div className="keybox">
        <div className="keyhead">
          <b>{user ? `SIGNED IN · ${user.name || user.email || "Account"}` : "SIGN IN TO ACCESS MARKET DATA"}</b>
        </div>
        <div className="keyactions">
          <button className="kbtn amber" disabled={busy} onClick={user ? logout : login}>{busy ? "PLEASE WAIT…" : user ? "SIGN OUT" : "SIGN IN WITH GOOGLE"}</button>
          {msg && <span className="keymsg" role="status">{msg}</span>}
        </div>
      </div>
    </Dialog>
  );
}

const EMPTY_SYMBOLS: string[] = [];
const EMPTY_INFO: Record<string, any> = {};

function UniverseModal() {
  const symbols = useStore((s) => s.ov?.settings?.symbols) ?? EMPTY_SYMBOLS;
  const symbolInfo = useStore((s) => s.ov?.settings?.symbolInfo) ?? EMPTY_INFO;
  const currentSymbol = useStore((s) => s.symbol);
  const [query, setQuery] = useState("");
  const normalized = query.trim().toUpperCase().replace(/[\/\-\s_]/g, "");
  const filtered = symbols.filter((symbol: string) => {
    const name = String(symbolInfo[symbol]?.name ?? "").toUpperCase();
    return !normalized || symbol.toUpperCase().replace(/[\/\-\s_]/g, "").includes(normalized) || name.includes(query.trim().toUpperCase());
  });

  return (
    <Dialog className="keys">
      <div className="ph">
        <span className="code">UNIV</span>Institutional Asset Universe
      </div>
      <input autoFocus type="search" value={query} onChange={(event) => setQuery(event.target.value)}
        placeholder="Search symbol or pair, e.g. SOL, SOLUSDT, SOL/USDT"
        aria-label="Search symbols" style={{ width: "100%", padding: "10px 12px", background: "var(--bg)", color: "var(--text)", border: "1px solid var(--line)" }} />
      <div className="pb scroll" style={{ maxHeight: "400px" }}>
        <table className="t">
          <thead>
            <tr>
              <th>Symbol</th>
              <th>Asset Name</th>
              <th>Category</th>
              <th className="r">Action</th>
            </tr>
          </thead>
          <tbody>
              {filtered.map((symbol: string) => (
              <tr key={symbol}>
                <td className="sym">{symbol}</td>
                <td>{symbolInfo[symbol]?.name ?? symbol}</td>
                <td className="muted">{symbolInfo[symbol]?.category ?? "Instrument"}</td>
                <td className="r">
                  <button
                    className={`mini ${symbol === currentSymbol ? "on" : ""}`}
                    onClick={() => {
                      selectSymbol(symbol);
                      setState({ modal: null });
                    }}
                  >
                    SELECT
                  </button>
                </td>
              </tr>
            ))}
            {filtered.length === 0 && <tr><td colSpan={4} className="muted" style={{ padding: 18 }}>
              {symbols.length ? `No pair in PIA catalog matches “${query}”. Feed may not be deployed or publishing yet.` : "PIA symbol catalog unavailable."}
            </td></tr>}
          </tbody>
        </table>
      </div>
    </Dialog>
  );
}
