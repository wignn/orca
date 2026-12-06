import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Navigation, Ship, Plane, Compass, Globe, RefreshCw } from "lucide-react";
import { VesselChart, type Flight, type GeointLayers, type GeointSelection } from "./VesselChart";
import { cargoCategory, isWorldBounds, parseSnapshot, vesselType, type Vessel, resolveVesselCategory, type VesselCategory, vesselCategoryColor } from "./model";
import { CHOKEPOINTS, type ChokePoint } from "./chokepoints";
import {
  BASE_MACRO_COUNTRIES,
  MACRO_METRICS,
  type CountryMacroDetails,
  type MacroMetricType,
  getCountryMacro,
  getProceduralCountryMacro,
  fetchLiveMacroSnapshot,
} from "../../lib/macroData";
import { useTheme } from "../../lib/theme";
import "./maritime.css";

const reportedTime = new Intl.DateTimeFormat("en-GB", { dateStyle: "short", timeStyle: "medium", timeZone: "UTC" });
const nav = ["Under way using engine", "At anchor", "Not under command", "Restricted maneuverability", "Constrained by draught", "Moored", "Aground", "Fishing", "Under sail"];
const unit = (value: number | null, suffix: string) => value === null ? null : `${value}${suffix}`;
const pad = (n: number) => String(n).padStart(2, "0");
const noCoverage: [] = [];

function VesselDetails({ vessel: v, stale, theme, onClose }: { vessel: Vessel; stale: boolean; theme: "dark" | "light"; onClose: () => void }) {
  const cat = resolveVesselCategory(v.type_code);
  const color = vesselCategoryColor(cat, theme);
  const fields = (rows: [string, string | number | null][]) => (
    <dl>
      {rows.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value ?? "Not reported"}</dd>
        </div>
      ))}
    </dl>
  );

  return (
    <article className="maritime-details" aria-label="Selected vessel">
      <div className="maritime-detail-heading">
        <div>
          <h2 style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <span style={{ display: "inline-block", width: 8, height: 8, borderRadius: "50%", background: color }} />
            {v.name ?? `MMSI ${v.mmsi}`}
          </h2>
          <p>
            <span className="tag" style={{ color, borderColor: color, fontSize: "9.5px", marginRight: 6 }}>
              {cat.toUpperCase()}
            </span>
            {stale ? "Stale position" : "Active position"}
          </p>
        </div>
        <button className="kbtn" onClick={onClose} aria-label="Clear selected vessel">
          Close
        </button>
      </div>

      {fields([
        ["MMSI", v.mmsi],
        ["IMO", v.imo],
        ["Call sign", v.call_sign],
        ["Vessel category", cat.toUpperCase()],
        ["Vessel type", vesselType(v.type_code)],
        ["Position", `${v.lat.toFixed(4)}°, ${v.lon.toFixed(4)}°`],
        ["Speed over ground", unit(v.sog, " kn")],
        ["Course over ground", unit(v.cog, "°")],
        ["True heading", unit(v.heading, "°")],
        ["Navigation status", v.nav_status === null ? null : nav[v.nav_status] ?? `AIS code ${v.nav_status}`],
        [v.position_time_source === "provider" ? "Position timestamp" : "Server received", `${reportedTime.format(v.position_at_ms)} UTC`],
      ])}

      <h3>Reported voyage</h3>
      {fields([
        ["Destination", v.destination],
        ["ETA", v.eta ? `${pad(v.eta[1])}/${pad(v.eta[0])} ${pad(v.eta[2])}:${pad(v.eta[3])} UTC` : null],
        ["AIS cargo category", cargoCategory(v.type_code)],
        ["Draught", unit(v.draught_m, " m")],
        ["Length", unit(v.length_m, " m")],
        ["Beam", unit(v.beam_m, " m")],
      ])}
    </article>
  );
}

function FlightDetails({ flight: f, onClose }: { flight: Flight; onClose: () => void }) {
  const fields = (rows: [string, string | number | null][]) => (
    <dl>
      {rows.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value ?? "Not reported"}</dd>
        </div>
      ))}
    </dl>
  );

  const altFt = f.altitude_m !== null ? Math.round(f.altitude_m * 3.28084) : null;
  const speedKmh = f.velocity_knots !== null ? Math.round(f.velocity_knots * 1.852) : null;

  return (
    <article className="maritime-details" aria-label="Selected aircraft">
      <div className="maritime-detail-heading">
        <div>
          <h2 style={{ display: "flex", alignItems: "center", gap: 6, color: "var(--geo-sky)" }}>
            <Plane size={16} />
            {f.callsign ?? `ICAO ${f.icao24}`}
          </h2>
          <p>
            <span className="tag" style={{ color: "var(--geo-sky)", borderColor: "var(--geo-sky)", fontSize: "9.5px", marginRight: 6 }}>
              ADS-B RADAR
            </span>
            {f.country ?? "International Flight"}
          </p>
        </div>
        <button className="kbtn" onClick={onClose} aria-label="Clear selected aircraft">
          Close
        </button>
      </div>

      {fields([
        ["Callsign", f.callsign ?? "—"],
        ["ICAO24 Transponder", f.icao24.toUpperCase()],
        ["Origin / Country", f.country ?? "—"],
        ["Position", `${f.lat.toFixed(4)}°, ${f.lon.toFixed(4)}°`],
        ["Barometric Altitude", f.altitude_m !== null ? `${Math.round(f.altitude_m)} m (${altFt?.toLocaleString()} ft)` : "—"],
        ["Ground Speed", f.velocity_knots !== null ? `${Math.round(f.velocity_knots)} kn (${speedKmh} km/h)` : "—"],
        ["Track Heading", f.heading !== null ? `${Math.round(f.heading)}°` : "—"],
        ["Airborne State", f.on_ground ? "On Ground" : "Airborne"],
      ])}
    </article>
  );
}

function ChokepointDetails({ cp, onClose }: { cp: ChokePoint; onClose: () => void }) {
  return (
    <article className="maritime-details" aria-label="Selected maritime chokepoint">
      <div className="maritime-detail-heading">
        <div>
          <h2 style={{ color: "var(--amber)" }}>{cp.name}</h2>
          <p>
            <span className={`tag ${cp.riskLevel === "CRITICAL" ? "err" : cp.riskLevel === "HIGH" ? "short" : "amb"}`} style={{ fontSize: "9.5px", marginRight: 6 }}>
              {cp.riskLevel} RISK
            </span>
            CHOKEPOINT CODE: {cp.shortCode}
          </p>
        </div>
        <button className="kbtn" onClick={onClose} aria-label="Clear selected chokepoint">
          Close
        </button>
      </div>

      <dl>
        <div>
          <dt>Coordinates</dt>
          <dd>{cp.coordinates[1].toFixed(2)}°N, {cp.coordinates[0].toFixed(2)}°E</dd>
        </div>
        <div>
          <dt>Daily Crude & Products</dt>
          <dd style={{ color: "var(--amber)", fontWeight: 700 }}>~{cp.throughputBpd} Million bpd</dd>
        </div>
        <div>
          <dt>Global Seaborne Share</dt>
          <dd>~{cp.globalSharePct}% of global seaborne traffic</dd>
        </div>
        <div>
          <dt>Bordering Nations</dt>
          <dd>{cp.controllingStates.join(", ")}</dd>
        </div>
      </dl>

      <h3>Geopolitical Significance</h3>
      <p style={{ color: "var(--text)", fontSize: "11px", lineHeight: "1.45" }}>{cp.description}</p>
    </article>
  );
}

function CountryDetails({
  country,
  macro,
  metric,
  onSelectMetric,
  onRefresh,
  isRefreshing,
  macroSource,
  onClose,
}: {
  country: { id: string; name: string };
  macro: CountryMacroDetails;
  metric: MacroMetricType;
  onSelectMetric: (m: MacroMetricType) => void;
  onRefresh: () => void;
  isRefreshing: boolean;
  macroSource: "python-sidecar" | "native";
  onClose: () => void;
}) {
  return (
    <article className="maritime-details" aria-label="Selected macroeconomic sovereign">
      <div className="maritime-detail-heading">
        <div>
          <h2 style={{ display: "flex", alignItems: "center", gap: 8, color: "var(--geo-sky)" }}>
            <span style={{ fontSize: "20px" }}>{macro.flag}</span>
            <span>{macro.name.toUpperCase()}</span>
          </h2>
          <p>
            <span className="tag" style={{ color: "var(--geo-sky)", borderColor: "var(--geo-sky)", fontSize: "9.5px", marginRight: 6 }}>
              {macro.id} · {macro.iso3}
            </span>
            <span>{macro.region}</span>
          </p>
        </div>
        <button className="kbtn" onClick={onClose} aria-label="Clear selected country">
          Close
        </button>
      </div>

      {/* Main Monetary & Central Bank Policy Banner */}
      <div style={{ background: "var(--geo-sky-bg)", border: "1px solid var(--geo-sky-border)", padding: "8px 10px", borderRadius: 4, margin: "8px 0" }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
          <div>
            <div style={{ fontSize: "10px", color: "var(--muted)", letterSpacing: "0.05em" }}>BENCHMARK POLICY RATE</div>
            <div style={{ fontSize: "18px", fontWeight: 700, color: "var(--geo-sky)", fontFamily: "var(--font-mono)" }}>
              {macro.policyRate.toFixed(2)}%
            </div>
            <div style={{ fontSize: "10px", color: "var(--text)" }}>{macro.policyRateName}</div>
          </div>
          <div style={{ textAlign: "right" }}>
            <span className={`tag ${macro.policyStance === "HAWKISH" ? "err" : macro.policyStance === "DOVISH" ? "up" : "amb"}`} style={{ fontSize: "9px" }}>
              {macro.policyStance} STANCE
            </span>
            <div style={{ fontSize: "9.5px", color: "var(--muted)", marginTop: 4 }}>
              Target: {macro.inflationTarget}
            </div>
          </div>
        </div>
      </div>

      <dl>
        <div>
          <dt>Inflation Rate (CPI YoY)</dt>
          <dd style={{ color: macro.inflationYoY > 4 ? "var(--err)" : macro.inflationYoY > 2.5 ? "var(--amber)" : "var(--up)", fontWeight: 700 }}>
            {macro.inflationYoY.toFixed(2)}%
          </dd>
        </div>
        <div>
          <dt>Real GDP Growth (YoY)</dt>
          <dd style={{ color: macro.gdpGrowthYoY > 0 ? "var(--up)" : "var(--err)", fontWeight: 700 }}>
            {macro.gdpGrowthYoY > 0 ? "+" : ""}{macro.gdpGrowthYoY.toFixed(2)}%
          </dd>
        </div>
        <div>
          <dt>Nominal GDP (USD)</dt>
          <dd>${macro.nominalGdpUsdTrillion.toFixed(2)} Trillion</dd>
        </div>
        <div>
          <dt>10Y Sovereign Bond Yield</dt>
          <dd style={{ color: "var(--amber)", fontWeight: 600 }}>{macro.yield10Y.toFixed(2)}%</dd>
        </div>
        <div>
          <dt>Unemployment Rate</dt>
          <dd>{macro.unemploymentRate.toFixed(2)}%</dd>
        </div>
        <div>
          <dt>Government Debt to GDP</dt>
          <dd>{macro.debtToGdp.toFixed(1)}% of GDP</dd>
        </div>
        <div>
          <dt>Central Bank</dt>
          <dd>{macro.centralBank}</dd>
        </div>
        <div>
          <dt>Governor / Chair</dt>
          <dd>{macro.governor}</dd>
        </div>
        <div>
          <dt>National Currency</dt>
          <dd>{macro.currency}</dd>
        </div>
        <div>
          <dt>Capital City</dt>
          <dd>{macro.capital}</dd>
        </div>
      </dl>

      <h3 style={{ marginTop: 12 }}>Switch Map Choropleth Metric</h3>
      <div className="seg" role="group" aria-label="Map metric switcher" style={{ display: "flex", flexWrap: "wrap", gap: 4, margin: "6px 0 10px 0" }}>
        {MACRO_METRICS.map((m) => (
          <button
            key={m.id}
            type="button"
            className={`kbtn mini ${metric === m.id ? "on" : ""}`}
            style={{ fontSize: "9px", padding: "2px 6px" }}
            onClick={() => onSelectMetric(m.id)}
          >
            {m.shortLabel}
          </button>
        ))}
      </div>

      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", borderTop: "1px solid var(--line)", paddingTop: 8, marginTop: 8, fontSize: "9.5px", color: "var(--muted)" }}>
        <span>Feed: <b style={{ color: macroSource === "python-sidecar" ? "var(--up)" : "var(--text)" }}>{macroSource === "python-sidecar" ? "PYTHON SIDECAR" : "EMBEDDED ENGINE"}</b></span>
        <button className="kbtn mini" disabled={isRefreshing} onClick={onRefresh} style={{ fontSize: "9px", padding: "1px 6px" }}>
          {isRefreshing ? "Polling..." : "↻ Refresh Feed"}
        </button>
      </div>
    </article>
  );
}

const EMPTY_FLIGHTS: Flight[] = [];

export default function VesselMap() {
  const { resolved: theme } = useTheme();
  const [snapshot, setSnapshot] = useState<{ data: ReturnType<typeof parseSnapshot>; received: number } | null>(null);
  const [flights, setFlights] = useState<Flight[]>([]);
  const [state, setState] = useState<"checking" | "disabled" | "polling" | "unavailable">("checking");
  const [now, setNow] = useState(() => performance.now());
  const [selected, setSelected] = useState<GeointSelection>(null);
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(60);

  // Layer switches
  const [layers, setLayers] = useState<GeointLayers>({
    vessels: true,
    flights: true,
    chokepoints: true,
    lanes: true,
    macro: false,
  });

  // Macro metrics & real-time polling state
  const [macroMetric, setMacroMetric] = useState<MacroMetricType>("inflation");
  const [macroSource, setMacroSource] = useState<"python-sidecar" | "native">("native");
  const [liveMacroData, setLiveMacroData] = useState<Record<string, CountryMacroDetails>>(BASE_MACRO_COUNTRIES);
  const [isRefreshingMacro, setIsRefreshingMacro] = useState(false);

  // Category filter for vessels
  const [vesselCat, setVesselCat] = useState<"all" | VesselCategory>("all");
  const [underwayOnly, setUnderwayOnly] = useState(false);
  const [hideStale, setHideStale] = useState(false);

  // Real-time Macro Polling
  const refreshMacro = async () => {
    setIsRefreshingMacro(true);
    try {
      const res = await fetchLiveMacroSnapshot();
      setLiveMacroData(res.data);
      setMacroSource(res.source);
    } catch (err) {
      console.debug("[VesselMap] Macro poll err:", err);
    } finally {
      setIsRefreshingMacro(false);
    }
  };

  useEffect(() => {
    void refreshMacro();
    const macroPollTimer = window.setInterval(() => {
      if (!document.hidden) void refreshMacro();
    }, 60000);
    return () => window.clearInterval(macroPollTimer);
  }, []);

  useEffect(() => {
    let active = true;
    let timer: number | undefined;

    const poll = async () => {
      if (!active) return;
      if (!document.hidden) {
        try {
          const [vesselData, flightData] = await Promise.all([
            invoke("maritime_preview_snapshot"),
            invoke<any>("get_flights_snapshot").catch(() => null),
          ]);

          if (!active) return;
          const parsedVessels = parseSnapshot(vesselData);
          const received = performance.now();
          setNow(received);
          setSnapshot({ data: parsedVessels, received });
          setState("polling");

          if (flightData?.flights && Array.isArray(flightData.flights)) {
            setFlights(flightData.flights);
          }
        } catch {
          if (active) setState("unavailable");
        }
      }
      if (active) timer = window.setTimeout(poll, 6000);
    };

    void invoke<boolean>("maritime_preview_enabled")
      .then((enabled) => {
        if (!active) return;
        if (enabled) void poll();
        else setState("disabled");
      })
      .catch(() => {
        if (active) setState("disabled");
      });

    const clock = window.setInterval(() => {
      if (!document.hidden) setNow(performance.now());
    }, 30_000);

    return () => {
      active = false;
      window.clearTimeout(timer);
      window.clearInterval(clock);
    };
  }, []);

  const data = snapshot?.data;
  const elapsed = snapshot ? Math.max(0, now - snapshot.received) : 0;
  const staleBucket = Math.floor(elapsed / 30_000);
  const bucketElapsed = staleBucket * 30_000;
  const stale = useCallback(
    (v: Vessel) => (data?.generated ?? 0) - v.position_at_ms + bucketElapsed >= (data?.stale ?? 0),
    [data?.generated, data?.stale, bucketElapsed],
  );
  const filter = query.trim().toLowerCase();

  const recentVessels = useMemo(() => {
    return (
      data?.vessels
        .filter((v) => data.generated - v.position_at_ms + bucketElapsed < data.expires)
        .sort((a, b) => b.position_at_ms - a.position_at_ms || a.mmsi - b.mmsi) ?? []
    );
  }, [data, bucketElapsed]);

  const matches = useMemo(() => {
    return recentVessels.filter((v) => {
      if (hideStale && stale(v)) return false;
      if (underwayOnly && (v.sog === null || v.sog < 1.0 || v.nav_status === 5 || v.nav_status === 6)) return false;
      if (vesselCat !== "all" && resolveVesselCategory(v.type_code) !== vesselCat) return false;
      if (!filter) return true;
      return [v.mmsi, v.name, v.imo, v.call_sign].some((x) => String(x ?? "").toLowerCase().includes(filter));
    });
  }, [recentVessels, vesselCat, filter, hideStale, underwayOnly, stale]);

  // Macro Search Matches
  const macroMatches = useMemo(() => {
    if (!filter) return [];
    return Object.values(liveMacroData).filter(
      (c) =>
        c.name.toLowerCase().includes(filter) ||
        c.id.toLowerCase().includes(filter) ||
        c.iso3.toLowerCase().includes(filter) ||
        c.region.toLowerCase().includes(filter)
    );
  }, [liveMacroData, filter]);

  const toggleLayer = (key: keyof GeointLayers) => {
    setLayers((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  // Selected Country Macro Resolution
  const selectedCountryMacro = useMemo(() => {
    if (selected?.type !== "country") return null;
    const found =
      liveMacroData[selected.data.id.toUpperCase()] ||
      getCountryMacro(selected.data.id) ||
      getCountryMacro(selected.data.name) ||
      getProceduralCountryMacro({ iso_a2: selected.data.id, name: selected.data.name });
    return found;
  }, [selected, liveMacroData]);

  return (
    <main className="view on maritime" aria-label="Global Geospatial Intelligence Workspace" style={{ display: "flex", flexDirection: "column", height: "calc(100vh - 80px)", overflow: "hidden" }}>

      {/* Top Geospatial Control Strip */}
      <div className="toolbar" style={{ display: "flex", alignItems: "center", gap: 10, padding: "2px 8px", background: "var(--bar)", borderBottom: "1px solid var(--line)" }}>
        <span className="code">MAP</span>
        <b style={{ fontSize: "11px", letterSpacing: "0.05em" }}>GLOBAL GEOPOLITICAL & LOGISTICS RADAR</b>

        {/* Layer Toggles */}
        <div className="seg" role="group" aria-label="Geospatial radar layers" style={{ marginLeft: 8 }}>
          <button
            type="button"
            className={`kbtn ${layers.vessels ? "on" : ""}`}
            style={{ fontSize: "10px", padding: "1px 6px" }}
            onClick={() => toggleLayer("vessels")}
          >
            {layers.vessels ? "✓" : "○"} VESSELS ({matches.length})
          </button>
          <button
            type="button"
            className={`kbtn ${layers.flights ? "on" : ""}`}
            style={{ fontSize: "10px", padding: "1px 6px" }}
            onClick={() => toggleLayer("flights")}
          >
            {layers.flights ? "✓" : "○"} FLIGHTS ({flights.length})
          </button>
          <button
            type="button"
            className={`kbtn ${layers.chokepoints ? "on" : ""}`}
            style={{ fontSize: "10px", padding: "1px 6px" }}
            onClick={() => toggleLayer("chokepoints")}
          >
            {layers.chokepoints ? "✓" : "○"} CHOKEPOINTS (9)
          </button>
          <button
            type="button"
            className={`kbtn ${layers.lanes ? "on" : ""}`}
            style={{ fontSize: "10px", padding: "1px 6px" }}
            onClick={() => toggleLayer("lanes")}
          >
            {layers.lanes ? "✓" : "○"} SEA LANES
          </button>
          <button
            type="button"
            className={`kbtn ${layers.macro ? "on" : ""}`}
            style={{ fontSize: "10px", padding: "1px 6px" }}
            onClick={() => toggleLayer("macro")}
          >
            {layers.macro ? "✓" : "○"} MACRO OVERLAY
          </button>
        </div>

        {/* Macro Metric Quick Selector when Macro Layer is Active */}
        {layers.macro && (
          <div className="seg" role="group" aria-label="Macro metric selector" style={{ display: "inline-flex", gap: 2 }}>
            {MACRO_METRICS.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`kbtn mini ${macroMetric === m.id ? "on" : ""}`}
                style={{ fontSize: "9px", padding: "1px 5px" }}
                onClick={() => setMacroMetric(m.id)}
              >
                {m.shortLabel}
              </button>
            ))}
          </div>
        )}

        {/* Vessel Category Filter */}
        {layers.vessels && !layers.macro && (
          <div style={{ display: "inline-flex", gap: 6, alignItems: "center" }}>
            <div className="seg" role="group" aria-label="Vessel category filter">
              {(["all", "tanker", "cargo", "passenger", "fishing", "tug"] as const).map((cat) => (
                <button
                  key={cat}
                  type="button"
                  className={`kbtn ${vesselCat === cat ? "on" : ""}`}
                  style={{
                    fontSize: "9.5px",
                    padding: "1px 5px",
                    color: cat === "all" || vesselCat === cat ? undefined : vesselCategoryColor(cat as any, theme),
                  }}
                  onClick={() => setVesselCat(cat)}
                >
                  {cat.toUpperCase()}
                </button>
              ))}
            </div>

            <div className="seg" role="group" aria-label="Navigation status filter">
              <button
                type="button"
                className={`kbtn ${underwayOnly ? "on" : ""}`}
                style={{ fontSize: "9.5px", padding: "1px 6px" }}
                onClick={() => setUnderwayOnly((v) => !v)}
                title="Filter moving vessels in open water (SOG >= 1 kn, excludes docked river barges)"
              >
                {underwayOnly ? "✓ UNDERWAY" : "○ ALL"}
              </button>
              <button
                type="button"
                className={`kbtn ${hideStale ? "on" : ""}`}
                style={{ fontSize: "9.5px", padding: "1px 6px" }}
                onClick={() => setHideStale((v) => !v)}
                title="Hide stale and inactive vessel positions"
              >
                {hideStale ? "✓ ACTIVE ONLY" : "○ ALL"}
              </button>
            </div>
          </div>
        )}

        <div className="ph-r" style={{ marginLeft: "auto", fontSize: "10.5px", display: "flex", gap: 10, alignItems: "center" }}>
          {layers.macro && (
            <span style={{ fontSize: "9.5px", color: macroSource === "python-sidecar" ? "var(--up)" : "var(--amber)" }}>
              MACRO: <b>{macroSource === "python-sidecar" ? "SIDECAR LIVE" : "EMBEDDED"}</b>
            </span>
          )}
          <span>
            AIS: <b style={{ color: state === "polling" ? "var(--up)" : "var(--amber)" }}>{state.toUpperCase()}</b>
          </span>
        </div>
      </div>

      {/* Main Map + Right Inspector Grid */}
      <div className="maritime-grid" style={{ flex: 1, minHeight: 0 }}>
        <VesselChart
          vessels={matches}
          flights={layers.flights ? flights : EMPTY_FLIGHTS}
          coverage={data?.coverage ?? noCoverage}
          selected={selected}
          layers={layers}
          macroMetric={macroMetric}
          liveMacroOverrides={liveMacroData}
          onPickVessel={(v) => setSelected({ type: "vessel", data: v })}
          onPickFlight={(f) => setSelected({ type: "flight", data: f })}
          onPickChokepoint={(cp) => setSelected({ type: "chokepoint", data: cp })}
          onPickCountry={(c) => setSelected({ type: "country", data: c })}
          isStale={stale}
        />

        {/* Right Inspector Panel */}
        <aside className="maritime-panel" aria-label="Geospatial entity inspector">
          <div className="maritime-search">
            <label htmlFor="maritime-search">
              Inspector <span>{matches.length} Vessels · {flights.length} Flights</span>
            </label>
            <input
              id="maritime-search"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setLimit(60);
              }}
              placeholder="Search vessel, flight, chokepoint, or country..."
            />
          </div>

          {/* Contextual Selection Views */}
          {selected?.type === "vessel" && (
            <VesselDetails vessel={selected.data} stale={stale(selected.data)} theme={theme} onClose={() => setSelected(null)} />
          )}

          {selected?.type === "flight" && (
            <FlightDetails flight={selected.data} onClose={() => setSelected(null)} />
          )}

          {selected?.type === "chokepoint" && (
            <ChokepointDetails cp={selected.data} onClose={() => setSelected(null)} />
          )}

          {selected?.type === "country" && selectedCountryMacro && (
            <CountryDetails
              country={selected.data}
              macro={selectedCountryMacro}
              metric={macroMetric}
              onSelectMetric={(m) => setMacroMetric(m)}
              onRefresh={refreshMacro}
              isRefreshing={isRefreshingMacro}
              macroSource={macroSource}
              onClose={() => setSelected(null)}
            />
          )}

          {/* Default List View when nothing specific is selected */}
          {!selected && (
            <div className="maritime-results" aria-label="Recent logistics items">

              {/* Matching Macro Countries when user typed search query */}
              {macroMatches.length > 0 && (
                <>
                  <div className="ph" style={{ fontSize: "10px", padding: "0 6px" }}>
                    <span>MATCHING COUNTRIES ({macroMatches.length})</span>
                  </div>
                  {macroMatches.map((c) => (
                    <button
                      key={c.id}
                      onClick={() => setSelected({ type: "country", data: { id: c.id, name: c.name } })}
                      style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}
                    >
                      <span style={{ display: "flex", alignItems: "center", gap: 6 }}>
                        <span style={{ fontSize: "14px" }}>{c.flag}</span>
                        <strong style={{ color: "var(--geo-sky)" }}>{c.name}</strong>
                        <small style={{ color: "var(--muted)" }}>{c.id}</small>
                      </span>
                      <span style={{ fontSize: "10px", color: "var(--amber)", fontFamily: "var(--font-mono)" }}>
                        Rate: {c.policyRate.toFixed(2)}% · CPI: {c.inflationYoY.toFixed(1)}%
                      </span>
                    </button>
                  ))}
                </>
              )}

              {/* Macro Economies Directory when Macro Overlay is On and no search filter */}
              {layers.macro && !filter && (
                <>
                  <div className="ph" style={{ fontSize: "10px", padding: "0 6px" }}>
                    <span>GLOBAL MACRO ECONOMIES (G20 & ASEAN)</span>
                  </div>
                  {Object.values(liveMacroData).slice(0, 15).map((c) => (
                    <button
                      key={c.id}
                      onClick={() => setSelected({ type: "country", data: { id: c.id, name: c.name } })}
                      style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}
                    >
                      <span style={{ display: "flex", alignItems: "center", gap: 6 }}>
                        <span style={{ fontSize: "14px" }}>{c.flag}</span>
                        <strong style={{ color: "var(--geo-sky)" }}>{c.name}</strong>
                      </span>
                      <span style={{ fontSize: "10px", fontFamily: "var(--font-mono)" }}>
                        Rate: <b style={{ color: "var(--amber)" }}>{c.policyRate.toFixed(2)}%</b> · GDP: <b style={{ color: "var(--up)" }}>+{c.gdpGrowthYoY.toFixed(1)}%</b>
                      </span>
                    </button>
                  ))}
                </>
              )}

              {/* 9 Strategic Chokepoints */}
              <div className="ph" style={{ fontSize: "10px", padding: "0 6px", marginTop: 8 }}>
                <span>9 STRATEGIC CHOKEPOINTS</span>
              </div>
              {CHOKEPOINTS.map((cp) => (
                <button
                  key={cp.id}
                  onClick={() => setSelected({ type: "chokepoint", data: cp })}
                  style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}
                >
                  <span style={{ color: "var(--amber)", fontWeight: 600 }}>{cp.name}</span>
                  <span className="tag amb" style={{ fontSize: "9px" }}>{cp.throughputBpd}M bpd</span>
                </button>
              ))}

              {/* Active Vessels */}
              <div className="ph" style={{ fontSize: "10px", padding: "0 6px", marginTop: 8 }}>
                <span>VESSELS ({matches.length})</span>
              </div>
              {matches.slice(0, limit).map((v) => {
                const cat = resolveVesselCategory(v.type_code);
                const color = vesselCategoryColor(cat, theme);
                return (
                  <button
                    key={v.mmsi}
                    onClick={() => setSelected({ type: "vessel", data: v })}
                    style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}
                  >
                    <span>
                      <strong style={{ color }}>{v.name ?? `MMSI ${v.mmsi}`}</strong>
                      <small>{v.mmsi} · {cat.toUpperCase()}</small>
                    </span>
                    <span>{stale(v) ? "Stale" : unit(v.sog, " kn") ?? "—"}</span>
                  </button>
                );
              })}
              {matches.length > limit && (
                <button className="kbtn mini" onClick={() => setLimit((l) => l + 60)}>
                  Show more vessels
                </button>
              )}
            </div>
          )}
        </aside>
      </div>
    </main>
  );
}
