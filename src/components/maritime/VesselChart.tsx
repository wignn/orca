import { useEffect, useRef, useState, useMemo } from "react";
import { Map as MapLibre, NavigationControl, setWorkerUrl, type GeoJSONSource, type StyleSpecification } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url";
import "maplibre-gl/dist/maplibre-gl.css";
import rawCountries from "../../alpha/components/macromaps/world-countries.json";
import { isWorldBounds, worldBounds, type Bounds, type Vessel, resolveVesselCategory, vesselCategoryColor } from "./model";
import { CHOKEPOINTS, CHOKEPOINTS_GEOJSON, type ChokePoint } from "./chokepoints";
import { SHIPPING_LANES_GEOJSON } from "./shippingLanes";
import { enrichCountriesGeoJson, type CountryMacroDetails, type MacroMetricType } from "../../lib/macroData";
import { useTheme } from "../../lib/theme";

setWorkerUrl(workerUrl);
const empty: GeoJSON.FeatureCollection = { type: "FeatureCollection", features: [] };
const tileHost = "https://tiles.openfreemap.org/";
const detailStyleUrls = {
  dark: `${tileHost}styles/fiord`,
  light: `${tileHost}styles/positron`,
} as const;

export interface Flight {
  icao24: string;
  callsign: string | null;
  country: string | null;
  lon: number;
  lat: number;
  altitude_m: number | null;
  velocity_knots: number | null;
  heading: number | null;
  on_ground: boolean;
}

export interface GeointLayers {
  vessels: boolean;
  flights: boolean;
  chokepoints: boolean;
  lanes: boolean;
  macro: boolean;
}

export type GeointSelection =
  | { type: "vessel"; data: Vessel }
  | { type: "flight"; data: Flight }
  | { type: "chokepoint"; data: ChokePoint }
  | { type: "country"; data: { id: string; name: string } }
  | null;

const COUNTRY_CENTROIDS: Record<string, [number, number]> = {
  US: [-98.5, 39.8], ID: [113.9, -0.7], CN: [104.1, 35.8], JP: [138.2, 36.2],
  DE: [10.4, 51.1], GB: [-3.4, 55.3], IN: [78.9, 20.5], BR: [-51.9, -14.2],
  RU: [95.0, 60.0], SA: [45.0, 23.8], SG: [103.8, 1.3], MY: [101.9, 4.2],
  TH: [100.9, 15.8], VN: [108.2, 14.0], PH: [121.7, 12.8], AU: [133.7, -25.2],
  KR: [127.7, 35.9], CA: [-106.3, 56.1], FR: [2.2, 46.2], IT: [12.5, 41.8],
  TR: [35.2, 38.9], MX: [-102.5, 23.6], CH: [8.2, 46.8], ZA: [24.0, -30.5],
  EG: [30.8, 26.8], ES: [-3.7, 40.4], NL: [5.2, 52.1], PL: [19.1, 51.9],
  SE: [18.6, 60.1], NO: [8.4, 60.4], AR: [-63.6, -38.4], NZ: [174.8, -40.9]
};

function getOfflineOverviewStyle(isLight: boolean): StyleSpecification {
  return {
    version: 8,
    sources: {
      offline_land: { type: "geojson", data: rawCountries as GeoJSON.FeatureCollection },
    },
    layers: [
      { id: "sea", type: "background", paint: { "background-color": isLight ? "#dbe7ee" : "#0c2029" } },
      {
        id: "land",
        type: "fill",
        source: "offline_land",
        paint: {
          "fill-color": isLight ? "#f2efe9" : "#1b252c",
          "fill-outline-color": isLight ? "#bfb8ac" : "#334552",
        },
      },
    ],
  };
}

function withOverlays(style: StyleSpecification, isLight: boolean): StyleSpecification {
  const laneGlowColor = isLight ? "#0284c7" : "#00e5ff";
  const laneLineColor = isLight ? "#0369a1" : "#67e8f9";
  const chokeColor = isLight ? "#b45309" : "#ff9e32";
  const chokeCoreColor = isLight ? "#fffdf9" : "#ffffff";
  const vesselStroke = isLight ? "#ffffff" : "#071217";
  const flightColor = isLight ? "#0369a1" : "#38bdf8";
  const flightStroke = isLight ? "#ffffff" : "#05131d";

  return {
    ...style,
    sources: {
      ...style.sources,
      macro_countries: { type: "geojson", data: empty },
      coverage: { type: "geojson", data: empty },
      vessels: { type: "geojson", data: empty },
      flights: { type: "geojson", data: empty },
      chokepoints: { type: "geojson", data: CHOKEPOINTS_GEOJSON },
      lanes: { type: "geojson", data: SHIPPING_LANES_GEOJSON },
    },
    layers: [
      ...style.layers,
      // Macro Choropleth over countries
      {
        id: "macro-overlay",
        type: "fill",
        source: "macro_countries",
        paint: {
          "fill-color": ["case", ["has", "macroColor"], ["get", "macroColor"], "#2563eb"],
          "fill-opacity": isLight ? 0.34 : 0.38,
          "fill-outline-color": isLight ? "#0284c7" : "#38bdf8",
        },
      },
      // Coverage Area bounds
      { id: "scan-area", type: "fill", source: "coverage", paint: { "fill-color": isLight ? "#0f766e" : "#6abbbd", "fill-opacity": 0.08 } },
      { id: "scan-limit", type: "line", source: "coverage", paint: { "line-color": isLight ? "#0f766e" : "#76bebe", "line-width": 1, "line-dasharray": [3, 4] } },

      // Shipping Lanes
      {
        id: "shipping-lanes-glow",
        type: "line",
        source: "lanes",
        layout: {
          "line-join": "round",
          "line-cap": "round",
        },
        paint: {
          "line-color": laneGlowColor,
          "line-width": 3.5,
          "line-opacity": isLight ? 0.22 : 0.28,
        },
      },
      {
        id: "shipping-lanes-line",
        type: "line",
        source: "lanes",
        layout: {
          "line-join": "round",
          "line-cap": "round",
        },
        paint: {
          "line-color": laneLineColor,
          "line-width": 1.4,
          "line-dasharray": [3, 3],
          "line-opacity": 0.85,
        },
      },

      // Choke Points
      {
        id: "chokepoints-beacon",
        type: "circle",
        source: "chokepoints",
        paint: {
          "circle-radius": 10,
          "circle-color": chokeColor,
          "circle-opacity": 0.25,
          "circle-stroke-width": 1.5,
          "circle-stroke-color": chokeColor,
        },
      },
      {
        id: "chokepoints-core",
        type: "circle",
        source: "chokepoints",
        paint: {
          "circle-radius": 4,
          "circle-color": chokeCoreColor,
          "circle-stroke-width": isLight ? 1 : 0,
          "circle-stroke-color": chokeColor,
        },
      },

      // Invisible Hitbox Layer for Vessels (wide click target)
      {
        id: "vessel-hitbox",
        type: "circle",
        source: "vessels",
        paint: {
          "circle-radius": 14,
          "circle-opacity": 0,
          "circle-stroke-width": 0,
        },
      },
      // Vessels Layer with Distinct Category Colors
      {
        id: "vessel-points",
        type: "circle",
        source: "vessels",
        paint: {
          "circle-radius": ["case", ["get", "selected"], 8.5, 5],
          "circle-color": [
            "case",
            ["get", "selected"], "#ffffff",
            ["get", "stale"], "#64748b",
            ["has", "color"], ["get", "color"],
            laneGlowColor
          ],
          "circle-stroke-width": 1.25,
          "circle-stroke-color": ["case", ["get", "selected"], chokeColor, vesselStroke],
        },
      },

      // Invisible Hitbox Layer for Flights (wide click target)
      {
        id: "flight-hitbox",
        type: "circle",
        source: "flights",
        paint: {
          "circle-radius": 14,
          "circle-opacity": 0,
          "circle-stroke-width": 0,
        },
      },
      // Flights Layer
      {
        id: "flight-points",
        type: "circle",
        source: "flights",
        paint: {
          "circle-radius": ["case", ["get", "selected"], 8, 4.5],
          "circle-color": ["case", ["get", "selected"], "#ffffff", flightColor],
          "circle-stroke-width": 1.25,
          "circle-stroke-color": ["case", ["get", "selected"], "#0284c7", flightStroke],
        },
      },
    ],
  };
}

async function loadGeointMapStyle(
  theme: "dark" | "light"
): Promise<{ style: StyleSpecification; status: "detail" | "overview" }> {
  const isLight = theme === "light";
  let chosenStyle = withOverlays(getOfflineOverviewStyle(isLight), isLight);
  let status: "detail" | "overview" = "overview";

  try {
    const res = await fetch(detailStyleUrls[theme]);
    if (res.ok) {
      const detailStyleJson: StyleSpecification = await res.json();
      chosenStyle = withOverlays(detailStyleJson, isLight);
      status = "detail";
    }
  } catch (err) {
    console.warn("[MapLibre] Using offline vector overview:", err);
  }

  return { style: chosenStyle, status };
}

function fit(map: MapLibre, coverage: Bounds[]) {
  const bounds: Bounds = coverage.length
    ? [
        Math.min(...coverage.map((b) => b[0])),
        Math.min(...coverage.map((b) => b[1])),
        Math.max(...coverage.map((b) => b[2])),
        Math.max(...coverage.map((b) => b[3])),
      ]
    : worldBounds;
  map.fitBounds(bounds, { padding: 36, duration: 0, maxZoom: 8 });
}

export function VesselChart({
  vessels,
  flights,
  coverage,
  selected,
  layers,
  macroMetric = "inflation",
  liveMacroOverrides,
  onPickVessel,
  onPickFlight,
  onPickChokepoint,
  onPickCountry,
  isStale,
}: {
  vessels: Vessel[];
  flights: Flight[];
  coverage: Bounds[];
  selected: GeointSelection;
  layers: GeointLayers;
  macroMetric?: MacroMetricType;
  liveMacroOverrides?: Record<string, Partial<CountryMacroDetails>>;
  onPickVessel: (v: Vessel) => void;
  onPickFlight: (f: Flight) => void;
  onPickChokepoint: (cp: ChokePoint) => void;
  onPickCountry: (country: { id: string; name: string }) => void;
  isStale: (v: Vessel) => boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MapLibre | null>(null);
  const { resolved: theme } = useTheme();
  const themeRef = useRef(theme);
  themeRef.current = theme;
  const appliedThemeRef = useRef<"dark" | "light" | null>(null);
  const [styleRevision, setStyleRevision] = useState(0);
  const [basemapStatus, setBasemapStatus] = useState<"detail" | "overview">("detail");
  const coverageKey = JSON.stringify(coverage);
  const fitted = useRef<string | null>(null);

  const selectedVesselMmsi = selected?.type === "vessel" ? selected.data.mmsi : null;
  const selectedFlightIcao = selected?.type === "flight" ? selected.data.icao24 : null;

  // Mutable refs to prevent stale closure in MapLibre event listeners
  const vesselsRef = useRef(vessels);
  vesselsRef.current = vessels;
  const flightsRef = useRef(flights);
  flightsRef.current = flights;
  const layersRef = useRef(layers);
  layersRef.current = layers;
  const onPickVesselRef = useRef(onPickVessel);
  onPickVesselRef.current = onPickVessel;
  const onPickFlightRef = useRef(onPickFlight);
  onPickFlightRef.current = onPickFlight;
  const onPickChokepointRef = useRef(onPickChokepoint);
  onPickChokepointRef.current = onPickChokepoint;
  const onPickCountryRef = useRef(onPickCountry);
  onPickCountryRef.current = onPickCountry;

  // Initialize MapLibre directly with detailed OpenFreeMap style
  useEffect(() => {
    if (!host.current) return;
    let map: MapLibre;
    let active = true;

    const initMap = async () => {
      const initialTheme = themeRef.current;
      const { style: chosenStyle, status } = await loadGeointMapStyle(initialTheme);
      if (active) setBasemapStatus(status);

      if (!active || !host.current) return;

      appliedThemeRef.current = initialTheme;
      map = new MapLibre({
        container: host.current,
        center: [102.5, 2.2], // Centered on Strait of Malacca
        zoom: 3.5,
        maxZoom: 18,
        renderWorldCopies: false,
        dragRotate: false,
        pitchWithRotate: false,
        touchPitch: false,
        transformRequest: (url) => (url.startsWith(tileHost) ? { url, referrerPolicy: "no-referrer" } : undefined),
        style: chosenStyle,
      });

      mapRef.current = map;
      map.touchZoomRotate.disableRotation();
      map.addControl(new NavigationControl({ showCompass: false }), "top-right");

      map.on("load", () => {
        if (active) setStyleRevision((v) => v + 1);
      });

      if (themeRef.current !== initialTheme) {
        const nextTheme = themeRef.current;
        void loadGeointMapStyle(nextTheme).then(({ style, status }) => {
          if (!active || mapRef.current !== map) return;
          appliedThemeRef.current = nextTheme;
          setBasemapStatus(status);
          map.once("style.load", () => {
            if (active && mapRef.current === map) setStyleRevision((v) => v + 1);
          });
          map.setStyle(style);
        });
      }

      // Vessel click handlers (both core point and wide invisible hitbox)
      const handleVesselClick = (e: any) => {
        const mmsi = Number(e.features?.[0]?.properties?.mmsi);
        if (!mmsi) return;
        const found = vesselsRef.current.find((v) => v.mmsi === mmsi);
        if (found) onPickVesselRef.current(found);
      };
      map.on("click", "vessel-points", handleVesselClick);
      map.on("click", "vessel-hitbox", handleVesselClick);

      // Flight click handlers (both core point and wide invisible hitbox)
      const handleFlightClick = (e: any) => {
        const icao = String(e.features?.[0]?.properties?.icao24 || "").toLowerCase();
        if (!icao) return;
        const found = flightsRef.current.find((f) => f.icao24.toLowerCase() === icao);
        if (found) onPickFlightRef.current(found);
      };
      map.on("click", "flight-points", handleFlightClick);
      map.on("click", "flight-hitbox", handleFlightClick);

      // Chokepoint click handlers
      const handleChokepointClick = (e: any) => {
        const id = e.features?.[0]?.properties?.id;
        if (!id) return;
        const found = CHOKEPOINTS.find((c) => c.id === id);
        if (found) onPickChokepointRef.current(found);
      };
      map.on("click", "chokepoints-beacon", handleChokepointClick);
      map.on("click", "chokepoints-core", handleChokepointClick);

      // Country polygon click handler
      map.on("click", "macro-overlay", (e) => {
        if (!layersRef.current.macro) return;

        // Prioritize point targets if clicked directly over a vessel, flight, or chokepoint
        const topFeatures = map.queryRenderedFeatures(e.point, {
          layers: ["vessel-points", "flight-points", "chokepoints-beacon"],
        });
        if (topFeatures && topFeatures.length > 0) return;

        const feat = e.features?.[0];
        if (!feat) return;
        const props = feat.properties || {};
        const iso = String(
          (props.iso_a2 && props.iso_a2 !== "-99" ? props.iso_a2 : "") ||
            props.wb_a2 ||
            props.postal ||
            props.sov_a3 ||
            props.adm0_a3 ||
            props.id ||
            ""
        ).toUpperCase();
        const name = String(props.name || props.admin || props.name_long || iso);
        if (iso || name) {
          onPickCountryRef.current({ id: iso || name, name });
        }
      });

      // Hover cursor styling for interactive layers
      const interactiveLayers = [
        "vessel-points",
        "vessel-hitbox",
        "flight-points",
        "flight-hitbox",
        "chokepoints-beacon",
        "chokepoints-core",
        "macro-overlay",
      ];
      interactiveLayers.forEach((layerId) => {
        map.on("mouseenter", layerId, () => {
          if (layerId === "macro-overlay" && !layersRef.current.macro) return;
          map.getCanvas().style.cursor = "pointer";
        });
        map.on("mouseleave", layerId, () => {
          map.getCanvas().style.cursor = "";
        });
      });
    };

    void initMap();

    const resize = new ResizeObserver(() => mapRef.current?.resize());
    resize.observe(host.current);

    return () => {
      active = false;
      resize.disconnect();
      mapRef.current?.remove();
      mapRef.current = null;
      appliedThemeRef.current = null;
      fitted.current = null;
    };
  }, []);

  // Re-apply basemap and overlay colors when theme changes
  useEffect(() => {
    const map = mapRef.current;
    if (!map || appliedThemeRef.current === null || appliedThemeRef.current === theme) return;
    let cancelled = false;

    void loadGeointMapStyle(theme).then(({ style, status }) => {
      if (cancelled || mapRef.current !== map) return;
      appliedThemeRef.current = theme;
      setBasemapStatus(status);
      map.once("style.load", () => {
        if (!cancelled && mapRef.current === map) setStyleRevision((v) => v + 1);
      });
      map.setStyle(style);
    });

    return () => {
      cancelled = true;
    };
  }, [theme]);

  // Update Macro Countries GeoJSON with dynamic choropleth colors only when layer is visible
  const macroLoadedRef = useRef(false);
  useEffect(() => {
    const map = mapRef.current;
    const source = map?.getSource<GeoJSONSource>("macro_countries");
    if (!map || !source) return;
    if (!layers.macro) {
      if (macroLoadedRef.current) {
        source.setData(empty);
        macroLoadedRef.current = false;
      }
      return;
    }

    const enriched = enrichCountriesGeoJson(rawCountries as any, macroMetric, liveMacroOverrides);
    source.setData(enriched);
    macroLoadedRef.current = true;
  }, [layers.macro, macroMetric, liveMacroOverrides, styleRevision]);

  // Update Coverage area polygon
  useEffect(() => {
    const map = mapRef.current;
    const source = map?.getSource<GeoJSONSource>("coverage");
    if (!map || !source) return;
    source.setData({
      type: "FeatureCollection",
      features: coverage
        .filter((b) => !isWorldBounds(b))
        .map(([w, s, e, n]) => ({
          type: "Feature",
          properties: {},
          geometry: { type: "Polygon", coordinates: [[[w, s], [e, s], [e, n], [w, n], [w, s]]] },
        })),
    });
    if (fitted.current !== coverageKey) {
      fit(map, coverage);
      fitted.current = coverageKey;
    }
  }, [coverage, coverageKey, styleRevision]);

  // Update Vessels GeoJSON with Distinct Colors only when vessels layer is visible
  const vesselsLoadedRef = useRef(false);
  useEffect(() => {
    const map = mapRef.current;
    const source = map?.getSource<GeoJSONSource>("vessels");
    if (!map || !source) return;
    if (!layers.vessels) {
      if (vesselsLoadedRef.current) {
        source.setData(empty);
        vesselsLoadedRef.current = false;
      }
      return;
    }

    source.setData({
      type: "FeatureCollection",
      features: vessels.map((v) => {
        const cat = resolveVesselCategory(v.type_code);
        const stale = isStale(v);
        return {
          type: "Feature",
          id: v.mmsi,
          properties: {
            mmsi: v.mmsi,
            name: v.name,
            selected: v.mmsi === selectedVesselMmsi,
            stale,
            category: cat,
            color: stale ? "#64748b" : vesselCategoryColor(cat, theme),
          },
          geometry: { type: "Point", coordinates: [v.lon, v.lat] },
        };
      }),
    });
    vesselsLoadedRef.current = true;
  }, [layers.vessels, vessels, styleRevision, selectedVesselMmsi, isStale, theme]);

  // Update Flights GeoJSON
  useEffect(() => {
    const map = mapRef.current;
    const source = map?.getSource<GeoJSONSource>("flights");
    if (!map || !source) return;

    source.setData({
      type: "FeatureCollection",
      features: flights.map((f) => ({
        type: "Feature",
        id: f.icao24,
        properties: {
          icao24: f.icao24,
          callsign: f.callsign ?? f.icao24,
          heading: f.heading ?? 0,
          selected: f.icao24 === selectedFlightIcao,
        },
        geometry: { type: "Point", coordinates: [f.lon, f.lat] },
      })),
    });
  }, [flights, styleRevision, selectedFlightIcao]);

  // Toggle Layer Visibilities
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !styleRevision) return;

    const setVisibility = (layerId: string, visible: boolean) => {
      if (map.getLayer(layerId)) {
        map.setLayoutProperty(layerId, "visibility", visible ? "visible" : "none");
      }
    };

    setVisibility("vessel-points", layers.vessels);
    setVisibility("vessel-hitbox", layers.vessels);
    setVisibility("flight-points", layers.flights);
    setVisibility("flight-hitbox", layers.flights);
    setVisibility("chokepoints-beacon", layers.chokepoints);
    setVisibility("chokepoints-core", layers.chokepoints);
    setVisibility("shipping-lanes-glow", layers.lanes);
    setVisibility("shipping-lanes-line", layers.lanes);
    setVisibility("macro-overlay", layers.macro);
  }, [layers, styleRevision]);

  // Re-center button
  const locate = () => {
    const map = mapRef.current;
    if (!map || !styleRevision) return;
    if (selected?.type === "vessel") {
      map.jumpTo({ center: [selected.data.lon, selected.data.lat], zoom: Math.max(map.getZoom(), 8) });
    } else if (selected?.type === "flight") {
      map.jumpTo({ center: [selected.data.lon, selected.data.lat], zoom: Math.max(map.getZoom(), 7) });
    } else if (selected?.type === "chokepoint") {
      map.jumpTo({ center: selected.data.coordinates, zoom: 6.5 });
    } else if (selected?.type === "country") {
      const coords = COUNTRY_CENTROIDS[selected.data.id.toUpperCase()];
      if (coords) {
        map.jumpTo({ center: coords, zoom: 4.5 });
      } else {
        fit(map, coverage);
      }
    } else {
      fit(map, coverage);
    }
  };

  return (
    <div className="maritime-chart">
      <div ref={host} className="maritime-canvas" aria-label="Global Geospatial Intelligence Map" />
      <div className="maritime-map-tools">
        <button className="kbtn mini" disabled={!styleRevision} onClick={locate}>
          {selected ? "Locate Target" : "Fit Coverage"}
        </button>
        <button className="kbtn mini" disabled={!styleRevision} onClick={() => mapRef.current && fit(mapRef.current, coverage)}>
          Global Fit
        </button>
        <span className="maritime-map-status" role="status">
          {basemapStatus === "detail"
            ? theme === "light"
              ? "OpenFreeMap Vector (Positron)"
              : "OpenFreeMap Vector (Fiord)"
            : "Vector Fallback"}
        </span>
      </div>
      <div className="maritime-map-note" style={{ display: "flex", gap: 12, alignItems: "center" }}>
        <span><b>Legend:</b></span>
        <span style={{ color: vesselCategoryColor("tanker", theme) }}>● Tanker</span>
        <span style={{ color: vesselCategoryColor("cargo", theme) }}>● Cargo</span>
        <span style={{ color: vesselCategoryColor("passenger", theme) }}>● Passenger</span>
        <span style={{ color: vesselCategoryColor("fishing", theme) }}>● Fishing</span>
        <span style={{ color: vesselCategoryColor("tug", theme) }}>● Tug</span>
        <span style={{ color: "var(--geo-sky)" }}>▲ Aircraft</span>
        <span style={{ color: "var(--amber)" }}>◎ Chokepoint</span>
        {layers.macro && (
          <span style={{ color: "var(--geo-sky)", marginLeft: 8 }}>
            ▦ Macro: <b>{macroMetric.toUpperCase().replace("_", " ")}</b>
          </span>
        )}
      </div>
    </div>
  );
}
