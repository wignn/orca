import { useEffect, useState, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Navigation, Ship } from "lucide-react";
import { VesselChart } from "./VesselChart";
import { cargoCategory, isWorldBounds, parseSnapshot, vesselType, type Vessel } from "./model";
import "./maritime.css";

const reportedTime = new Intl.DateTimeFormat("en-GB", { dateStyle: "short", timeStyle: "medium", timeZone: "UTC" });
const nav = ["Under way using engine", "At anchor", "Not under command", "Restricted maneuverability", "Constrained by draught", "Moored", "Aground", "Fishing", "Under sail"];
const unit = (value: number | null, suffix: string) => value === null ? null : `${value}${suffix}`;
const pad = (n: number) => String(n).padStart(2, "0");
const noCoverage: [] = [];

function VesselDetails({ vessel: v, stale, onClose }: { vessel: Vessel; stale: boolean; onClose: () => void }) {
  const fields = (rows: [string, string | number | null][]) => <dl>{rows.map(([label, value]) =>
    <div key={label}><dt>{label}</dt><dd>{value ?? "Not reported"}</dd></div>)}</dl>;
  return <article className="maritime-details" aria-label="Selected vessel">
    <div className="maritime-detail-heading"><div><h2>{v.name ?? `MMSI ${v.mmsi}`}</h2><p>{stale ? "Stale position" : "Recent position"}</p></div>
      <button className="kbtn" onClick={onClose} aria-label="Clear selected vessel">Close</button></div>
    {fields([["MMSI", v.mmsi], ["IMO", v.imo], ["Call sign", v.call_sign], ["Vessel type", vesselType(v.type_code)],
      ["Position", `${v.lat.toFixed(4)}°, ${v.lon.toFixed(4)}°`], ["Speed over ground", unit(v.sog, " kn")],
      ["Course over ground", unit(v.cog, "°")], ["True heading", unit(v.heading, "°")],
      ["Navigation status", v.nav_status === null ? null : nav[v.nav_status] ?? `AIS code ${v.nav_status}`],
      [v.position_time_source === "provider" ? "Position timestamp" : "Server received", `${reportedTime.format(v.position_at_ms)} UTC`]])}
    <h3>Reported voyage</h3>
    {fields([["Destination", v.destination], ["ETA (no year)", v.eta ? `${pad(v.eta[1])}/${pad(v.eta[0])} ${pad(v.eta[2])}:${pad(v.eta[3])} UTC` : null],
      ["AIS cargo category", cargoCategory(v.type_code)], ["Draught", unit(v.draught_m, " m")],
      ["Length", unit(v.length_m, " m")], ["Beam", unit(v.beam_m, " m")]])}
    <p>AIS reports are not verified. Cargo categories do not identify goods onboard; no manifest is available.</p>
  </article>;
}

export default function VesselMap() {
  const [snapshot, setSnapshot] = useState<{ data: ReturnType<typeof parseSnapshot>; received: number } | null>(null);
  const [state, setState] = useState<"checking" | "disabled" | "polling" | "unavailable">("checking");
  const [now, setNow] = useState(() => performance.now());
  const [selected, setSelected] = useState<number | null>(null);
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(60);
  useEffect(() => {
    let active = true;
    let timer: number | undefined;
    const poll = async () => {
      if (!active) return;
      if (!document.hidden) {
        try {
          const data = parseSnapshot(await invoke("maritime_preview_snapshot"));
          if (!active) return;
          const received = performance.now();
          setNow(received);
          setSnapshot({ data, received });
          setState("polling");
        } catch { if (active) setState("unavailable"); }
      }
      if (active) timer = window.setTimeout(poll, 5000);
    };
    void invoke<boolean>("maritime_preview_enabled").then(enabled => {
      if (!active) return;
      if (enabled) void poll();
      else setState("disabled");
    }).catch(() => { if (active) setState("disabled"); });
    const clock = window.setInterval(() => { if (!document.hidden) setNow(performance.now()); }, 5000);
    return () => { active = false; window.clearTimeout(timer); window.clearInterval(clock); };
  }, []);

  const data = snapshot?.data;
  const global = data?.coverage.length === 1 && isWorldBounds(data.coverage[0]);
  const elapsed = snapshot ? Math.max(0, now - snapshot.received) : 0;
  const age = (v: Vessel) => (data?.generated ?? 0) - v.position_at_ms + elapsed;
  const stale = (v: Vessel) => age(v) >= (data?.stale ?? 0);
  const filter = query.trim().toLowerCase();
  const recent = useMemo(() => data?.vessels.filter(v => data.generated - v.position_at_ms + elapsed < data.expires)
    .sort((a, b) => b.position_at_ms - a.position_at_ms || a.mmsi - b.mmsi) ?? [], [data, elapsed]);
  const matches = recent.filter(v => !filter || [v.mmsi, v.name, v.imo, v.call_sign].some(x => String(x ?? "").toLowerCase().includes(filter)));
  const vessel = recent.find(v => v.mmsi === selected) ?? null;
  const label = state === "disabled" ? "Preview disabled" : state === "unavailable" ? "Private feed unavailable" :
    data?.status === "connected" ? "Feed connected" : data?.status === "reconnecting" ? "Reconnecting" : "Connecting";
  return <main className="view on maritime" aria-label="Vessel map workspace">
    <header className="maritime-header">
      <div><h1><Navigation size={19} aria-hidden="true" /> Vessel map</h1><p>AIS Stream · {global ? "Global preview · Recent reports only" : "Private preview"} · Not for navigation</p></div>
      <div role="status" className="maritime-feed" data-live={state === "polling" && data?.status === "connected"}>{label}</div>
    </header>
    <div className="maritime-grid">
      <VesselChart vessels={matches} coverage={data?.coverage ?? noCoverage} selected={vessel} onPick={setSelected} isStale={stale} />
      <aside className="maritime-panel" aria-label="Vessel list and details">
        <div className="maritime-search"><label htmlFor="maritime-search">Vessels <span>{matches.length} / {recent.length}</span></label>
          <input id="maritime-search" value={query} onChange={e => { setQuery(e.target.value); setLimit(60); }} placeholder="Search name, MMSI, IMO or call sign" />
        </div>
        {vessel ? <VesselDetails vessel={vessel} stale={stale(vessel)} onClose={() => setSelected(null)} /> : selected !== null ?
          <p className="maritime-instruction">The selected vessel is no longer in the snapshot. Select another vessel below.</p> : null}
        {!matches.length ? <p className="maritime-instruction"><Ship size={18} aria-hidden="true" /> {state === "disabled" ? "Live positions require the private AIS preview." :
          state === "unavailable" ? "Check the private feed connection. The map will retry automatically." : filter && recent.length ? "No vessels match this search." :
            "No recent vessel positions received for this region."}</p> :
          <div className="maritime-results" aria-label="Matching vessels">
            {matches.slice(0, limit).map(v => <button key={v.mmsi} aria-pressed={v.mmsi === selected} onClick={() => setSelected(v.mmsi)}>
              <span>{v.name ?? `MMSI ${v.mmsi}`}<small>{v.mmsi} / {vesselType(v.type_code)}</small></span>
              <span>{stale(v) ? "Stale" : unit(v.sog, " kn") ?? "—"}</span>
            </button>)}
            {matches.length > limit && <button className="kbtn" onClick={() => setLimit(limit + 60)}>Show more vessels</button>}
          </div>}
      </aside>
    </div>
  </main>;
}
