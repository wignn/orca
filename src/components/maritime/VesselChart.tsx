import { useEffect, useRef, useState } from "react";
import { Map as MapLibre, NavigationControl, setWorkerUrl, type GeoJSONSource, type StyleSpecification } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url";
import "maplibre-gl/dist/maplibre-gl.css";
import countries from "../../alpha/components/macromaps/world-countries.json";
import { isWorldBounds, worldBounds, type Bounds, type Vessel } from "./model";

setWorkerUrl(workerUrl);
const empty: GeoJSON.FeatureCollection = { type: "FeatureCollection", features: [] };
const tileHost = "https://tiles.openfreemap.org/";
const detailStyle = `${tileHost}styles/fiord`;
const detailSource = "openmaptiles";
const overviewStyle: StyleSpecification = { version: 8, sources: {
  land: { type: "geojson", data: countries as GeoJSON.FeatureCollection },
}, layers: [
  { id: "sea", type: "background", paint: { "background-color": "#0c2029" } },
  { id: "land", type: "fill", source: "land", paint: { "fill-color": "#263138", "fill-outline-color": "#50606a" } },
] };

function withOverlays(style: StyleSpecification): StyleSpecification {
  return { ...style, sources: { ...style.sources,
    coverage: { type: "geojson", data: empty },
    vessels: { type: "geojson", data: empty },
  }, layers: [
    ...style.layers,
    { id: "scan-area", type: "fill", source: "coverage", paint: { "fill-color": "#6abbbd", "fill-opacity": .08 } },
    { id: "scan-limit", type: "line", source: "coverage", paint: { "line-color": "#76bebe", "line-width": 1, "line-dasharray": [3, 4] } },
    { id: "vessel-points", type: "circle", source: "vessels", paint: {
      "circle-radius": ["case", ["get", "selected"], 8, 5],
      "circle-color": ["case", ["get", "selected"], "#ffb35b", ["get", "stale"], "#80979f", "#7cddd3"],
      "circle-stroke-width": 1.5, "circle-stroke-color": "#0c2029",
    } },
  ] };
}

function fit(map: MapLibre, coverage: Bounds[]) {
  const bounds: Bounds = coverage.length ? [Math.min(...coverage.map(b => b[0])), Math.min(...coverage.map(b => b[1])),
    Math.max(...coverage.map(b => b[2])), Math.max(...coverage.map(b => b[3]))] : worldBounds;
  map.fitBounds(bounds, { padding: 36, duration: 0, maxZoom: 8 });
}

export function VesselChart({ vessels, coverage, selected, onPick, isStale }: {
  vessels: Vessel[]; coverage: Bounds[]; selected: Vessel | null; onPick: (mmsi: number) => void; isStale: (v: Vessel) => boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MapLibre | null>(null);
  const pick = useRef(onPick);
  pick.current = onPick;
  const retry = useRef<(() => void) | null>(null);
  const [styleRevision, setStyleRevision] = useState(0);
  const [basemap, setBasemap] = useState<"loading" | "detail" | "overview">("loading");
  const [failed, setFailed] = useState(false);
  const coverageKey = JSON.stringify(coverage);
  const regional = coverage.length > 0 && !coverage.some(isWorldBounds);
  const fitted = useRef<string | null>(null);

  useEffect(() => {
    if (!host.current) return;
    let map: MapLibre;
    try {
      map = new MapLibre({ container: host.current, center: [116, -2], zoom: 4, maxZoom: 18, renderWorldCopies: false,
        dragRotate: false, pitchWithRotate: false, touchPitch: false,
        transformRequest: url => url.startsWith(tileHost) ? { url, referrerPolicy: "no-referrer" } : undefined,
        style: withOverlays(overviewStyle),
      });
    } catch { setFailed(true); return; }
    mapRef.current = map;
    map.touchZoomRotate.disableRotation();
    map.addControl(new NavigationControl({ showCompass: false }), "top-right");
    let attempt = 0;
    let active = true;
    let detailed = false;
    let hasTiles = false;
    let timer: number | undefined;
    let request: AbortController | undefined;
    const showOverview = () => {
      if (!active) return;
      window.clearTimeout(timer);
      request?.abort();
      if (detailed) {
        detailed = false;
        map.setStyle(withOverlays(overviewStyle), { diff: false });
      }
      setBasemap("overview");
    };
    const loadDetail = async () => {
      const id = ++attempt;
      const controller = new AbortController();
      request = controller;
      hasTiles = false;
      setBasemap("loading");
      timer = window.setTimeout(showOverview, 8000);
      try {
        const response = await fetch(detailStyle, { signal: controller.signal, credentials: "omit", referrerPolicy: "no-referrer" });
        if (!response.ok) throw new Error("Basemap style unavailable");
        const style: StyleSpecification = await response.json();
        if (!active || id !== attempt || controller.signal.aborted) return;
        if (style.sources?.[detailSource]?.type !== "vector" || !Array.isArray(style.layers)) throw new Error("Invalid basemap style");
        detailed = true;
        map.setStyle(withOverlays(style), { diff: false });
      } catch {
        if (id === attempt && !controller.signal.aborted) showOverview();
      }
    };
    retry.current = () => { void loadDetail(); };
    map.on("style.load", () => setStyleRevision(value => value + 1));
    map.on("sourcedata", event => {
      if (!detailed || hasTiles || event.sourceId !== detailSource || !event.coord) return;
      hasTiles = true;
      window.clearTimeout(timer);
      setBasemap("detail");
    });
    map.on("error", event => {
      const sourceId = "sourceId" in event ? event.sourceId : undefined;
      if (!detailed || (sourceId !== detailSource && (sourceId !== undefined || hasTiles))) return;
      const id = attempt;
      // A style validation error can fire while MapLibre is still installing the style.
      queueMicrotask(() => { if (detailed && id === attempt) showOverview(); });
    });
    map.on("click", "vessel-points", event => {
      const id = event.features?.[0]?.properties?.mmsi;
      if (typeof id === "number") pick.current(id);
    });
    map.on("mouseenter", "vessel-points", () => { map.getCanvas().style.cursor = "pointer"; });
    map.on("mouseleave", "vessel-points", () => { map.getCanvas().style.cursor = ""; });
    const resize = new ResizeObserver(() => map.resize());
    resize.observe(host.current);
    void loadDetail();
    return () => {
      active = false;
      window.clearTimeout(timer);
      request?.abort();
      resize.disconnect();
      retry.current = null;
      mapRef.current = null;
      fitted.current = null;
      map.remove();
    };
  }, []);

  useEffect(() => {
    const map = mapRef.current;
    const source = map?.getSource<GeoJSONSource>("coverage");
    if (!map || !source) return;
    source.setData({ type: "FeatureCollection", features: coverage.filter(b => !isWorldBounds(b)).map(([w, s, e, n]) => ({
      type: "Feature", properties: {}, geometry: { type: "Polygon", coordinates: [[[w, s], [e, s], [e, n], [w, n], [w, s]]] },
    })) });
    if (fitted.current !== coverageKey) {
      fit(map, coverage);
      fitted.current = coverageKey;
    }
  }, [coverage, coverageKey, styleRevision]);

  useEffect(() => {
    const points = [...vessels.filter(v => v.mmsi !== selected?.mmsi), ...(selected ? [selected] : [])];
    mapRef.current?.getSource<GeoJSONSource>("vessels")?.setData({ type: "FeatureCollection", features: points.map(v => ({
      type: "Feature", id: v.mmsi, properties: { mmsi: v.mmsi, selected: v.mmsi === selected?.mmsi, stale: isStale(v) },
      geometry: { type: "Point", coordinates: [v.lon, v.lat] },
    })) });
  }, [vessels, styleRevision, selected, isStale]);

  const locate = () => {
    const map = mapRef.current;
    if (!map || !styleRevision) return;
    if (selected) map.jumpTo({ center: [selected.lon, selected.lat], zoom: Math.max(map.getZoom(), 9) });
    else fit(map, coverage);
  };
  return <div className="maritime-chart">
    <div ref={host} className="maritime-canvas" aria-label="Vessel position map" />
    {failed ? <p className="maritime-map-note">Map unavailable. Use the vessel list.</p> :
      <div className="maritime-map-tools">
        <button className="kbtn" disabled={!styleRevision} onClick={locate}>{selected ? "Locate vessel" : "Fit coverage"}</button>
        {selected && <button className="kbtn" disabled={!styleRevision} onClick={() => mapRef.current && fit(mapRef.current, coverage)}>Fit coverage</button>}
        {basemap === "loading" && <span className="maritime-map-status" role="status">Loading detailed map…</span>}
        {basemap === "overview" && <button className="kbtn" onClick={() => retry.current?.()}>Overview only · Retry detailed map</button>}
      </div>}
    <div className="maritime-map-note">{regional && <span>Dashed line: feed region</span>}<span>Gray: stale position</span></div>
  </div>;
}
