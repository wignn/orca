/**
 * Strategic Global Maritime Choke Points
 * Critical geopolitical bottlenecks for global seaborne crude, LNG, and containerized trade.
 */

export interface ChokePoint {
  id: string;
  name: string;
  shortCode: string;
  coordinates: [number, number]; // [lon, lat]
  throughputBpd: number; // Million barrels/day of petroleum/liquids
  globalSharePct: number; // Estimated % of global seaborne trade / oil
  controllingStates: string[];
  riskLevel: "CRITICAL" | "HIGH" | "ELEVATED" | "STANDARD";
  description: string;
}

export const CHOKEPOINTS: ChokePoint[] = [
  {
    id: "malacca",
    name: "Strait of Malacca",
    shortCode: "MLC",
    coordinates: [102.5, 2.2],
    throughputBpd: 16.0,
    globalSharePct: 25.0,
    controllingStates: ["Indonesia", "Malaysia", "Singapore"],
    riskLevel: "ELEVATED",
    description: "Main corridor connecting the Indian Ocean to the South China Sea and East Asian industrial economies. Carries over 85,000 vessels annually.",
  },
  {
    id: "hormuz",
    name: "Strait of Hormuz",
    shortCode: "HMZ",
    coordinates: [56.4, 26.6],
    throughputBpd: 21.0,
    globalSharePct: 21.0,
    controllingStates: ["Iran", "Oman", "UAE"],
    riskLevel: "CRITICAL",
    description: "The world's most critical petroleum bottleneck. Transits 21 million barrels of petroleum and petroleum products daily (1/5th of global oil consumption).",
  },
  {
    id: "suez",
    name: "Suez Canal",
    shortCode: "SEZ",
    coordinates: [32.35, 30.7],
    throughputBpd: 5.5,
    globalSharePct: 12.0,
    controllingStates: ["Egypt"],
    riskLevel: "HIGH",
    description: "Man-made waterway connecting the Mediterranean Sea to the Red Sea, enabling the shortest maritime route between Europe and Asia without circumnavigating Africa.",
  },
  {
    id: "bab-el-mandeb",
    name: "Bab el-Mandeb",
    shortCode: "BEM",
    coordinates: [43.35, 12.6],
    throughputBpd: 4.8,
    globalSharePct: 9.0,
    controllingStates: ["Djibouti", "Yemen", "Eritrea"],
    riskLevel: "CRITICAL",
    description: "Strategic link between the Horn of Africa and the Arabian Peninsula leading to the Red Sea and Suez. Prime security flashpoint due to maritime threats and drone strikes.",
  },
  {
    id: "panama",
    name: "Panama Canal",
    shortCode: "PNM",
    coordinates: [-79.9, 9.1],
    throughputBpd: 1.0,
    globalSharePct: 5.0,
    controllingStates: ["Panama"],
    riskLevel: "ELEVATED",
    description: "Connects the Atlantic and Pacific oceans. Essential for US Gulf Coast LNG shipments to Asia and containerized freight between East Asia and US East Coast.",
  },
  {
    id: "bosporus",
    name: "Turkish Straits (Bosporus / Dardanelles)",
    shortCode: "BOS",
    coordinates: [29.05, 41.1],
    throughputBpd: 3.0,
    globalSharePct: 3.5,
    controllingStates: ["Turkey"],
    riskLevel: "ELEVATED",
    description: "Key passage connecting the Black Sea to the Mediterranean. Vital artery for Russian and Central Asian oil, grain, and agricultural exports.",
  },
  {
    id: "danish",
    name: "Danish Straits",
    shortCode: "DNS",
    coordinates: [11.1, 55.6],
    throughputBpd: 3.2,
    globalSharePct: 3.0,
    controllingStates: ["Denmark", "Sweden"],
    riskLevel: "STANDARD",
    description: "Series of channels (Oresund, Great Belt, Little Belt) connecting the Baltic Sea to the North Sea. Primary outlet for Baltic and Russian seaborne petroleum exports.",
  },
  {
    id: "cape-good-hope",
    name: "Cape of Good Hope",
    shortCode: "CGH",
    coordinates: [18.48, -34.35],
    throughputBpd: 5.8,
    globalSharePct: 10.0,
    controllingStates: ["South Africa"],
    riskLevel: "STANDARD",
    description: "Southern tip of Africa providing alternate bypass route for shipping rerouting around Red Sea and Suez Canal security disruptions. Adds 10-14 days sailing time.",
  },
  {
    id: "taiwan-strait",
    name: "Taiwan Strait",
    shortCode: "TWS",
    coordinates: [119.5, 24.3],
    throughputBpd: 7.2,
    globalSharePct: 20.0,
    controllingStates: ["Taiwan", "China"],
    riskLevel: "HIGH",
    description: "Major passage connecting the South China Sea and East China Sea. Transits nearly half of global container fleet voyages and key semiconductor supply chains.",
  },
];

export const CHOKEPOINTS_GEOJSON: GeoJSON.FeatureCollection<GeoJSON.Point> = {
  type: "FeatureCollection",
  features: CHOKEPOINTS.map((cp) => ({
    type: "Feature",
    id: cp.id,
    geometry: {
      type: "Point",
      coordinates: cp.coordinates,
    },
    properties: {
      id: cp.id,
      name: cp.name,
      shortCode: cp.shortCode,
      throughputBpd: cp.throughputBpd,
      globalSharePct: cp.globalSharePct,
      riskLevel: cp.riskLevel,
      controllingStates: cp.controllingStates.join(", "),
      description: cp.description,
    },
  })),
};
