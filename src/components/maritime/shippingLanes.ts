/**
 * Major Global Maritime Shipping Lanes (High-Precision Nautical Waypoints)
 * Precision marine traffic corridors following IMO Traffic Separation Schemes (TSS)
 * and deep-water oceanic navigation routes.
 *
 * All waypoints are placed strictly in open maritime waters, straits, and canals,
 * avoiding landmasses. Trans-Pacific routes are cleanly segmented at the 180° / -180°
 * antimeridian to prevent horizontal projection distortion.
 */

export const SHIPPING_LANES_GEOJSON: GeoJSON.FeatureCollection<GeoJSON.LineString> = {
  type: "FeatureCollection",
  features: [
    // -------------------------------------------------------------------------
    // 1. Asia - Europe Mega Highway (Via Malacca, Bab el-Mandeb, Suez & Dover)
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "asia-europe",
      properties: {
        id: "asia-europe",
        name: "Asia - Europe Maritime Highway",
        commodity: "Containerized Consumer Goods, Electronics & Manufactured Freight",
        annualTonnage: "1.2 Billion Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          // Shanghai & East China Sea
          [122.1, 31.1],
          [122.5, 30.0],
          [121.8, 27.5],
          // Taiwan Strait Navigation Corridor
          [119.8, 24.5],
          [117.5, 22.8],
          // South China Sea Deep Water Route
          [114.5, 21.5], // Hong Kong approach
          [112.5, 18.0],
          [110.8, 14.0], // East of Vietnam coast
          [109.2, 10.5],
          [107.5, 8.2],  // South of Ca Mau Peninsula
          [105.0, 5.0],  // Gulf of Thailand approach
          // Malacca & Singapore Straits (Precision TSS Channel)
          [104.3, 2.0],  // East Singapore Strait
          [103.8, 1.25], // Singapore Anchorage / Phillips Channel
          [103.1, 1.45], // Kukup Channel
          [102.1, 2.15], // Malacca Road
          [101.1, 2.8],  // Port Klang approach
          [100.1, 4.0],  // One Fathom Bank
          [98.7, 5.3],   // Off Penang
          [96.8, 5.8],   // North Sumatra
          [95.3, 5.95],  // Pulau Weh / Banda Aceh passage
          // Indian Ocean & Sri Lanka Rounding
          [90.0, 5.8],
          [84.0, 5.6],
          [80.6, 5.8],   // South of Dondra Head, Sri Lanka
          [77.0, 6.5],
          [70.0, 9.0],   // Central Arabian Sea
          [60.0, 11.5],  // Southwest Arabian Sea
          [54.0, 12.3],  // Socotra Passage
          // Gulf of Aden (Internationally Recommended Transit Corridor - IRTC)
          [49.0, 12.0],
          [45.5, 12.1],
          [43.8, 12.4],
          // Bab el-Mandeb Chokepoint
          [43.35, 12.6],
          [42.6, 13.8],
          // Red Sea Deep Navigation Channel
          [41.5, 15.5],
          [39.5, 18.5],
          [37.5, 22.0],
          [35.0, 26.5],
          // Gulf of Suez & Suez Canal
          [33.7, 28.0],
          [32.6, 29.8],
          [32.35, 30.7], // Suez Canal Midpoint (Great Bitter Lake)
          [32.3, 31.3],  // Port Said Exit
          // Mediterranean Sea Corridor
          [30.5, 32.5],
          [26.0, 34.2],  // South of Crete
          [21.5, 35.5],  // Ionian Basin
          [16.0, 36.3],  // South of Sicily / Malta Channel
          [11.5, 37.4],  // Cape Bon passage
          [6.5, 37.8],   // Algerian Basin
          [0.5, 36.8],
          [-3.0, 36.2],  // Alboran Sea
          // Strait of Gibraltar
          [-5.35, 35.95],
          [-6.2, 36.0],  // Atlantic Outflow
          // Iberian Atlantic Seaboard
          [-8.9, 36.8],  // Cape St. Vincent
          [-9.6, 38.6],  // Cabo da Roca
          [-9.5, 42.0],
          [-9.3, 43.5],  // Cabo Finisterre
          // Bay of Biscay Deep Route
          [-6.0, 46.5],
          [-5.0, 48.4],  // Ushant TSS (Ouessant)
          // English Channel & Dover Strait
          [-3.0, 49.6],  // Mid Channel
          [-0.5, 50.2],
          [1.4, 51.0],   // Strait of Dover
          [2.0, 51.3],   // Pas-de-Calais
          // North Sea Ports (Rotterdam / Europort)
          [3.5, 51.9],
          [4.1, 51.95],
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 2. Middle East - East Asia Crude Arteries (Persian Gulf to Tokyo Bay)
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "persian-gulf-asia",
      properties: {
        id: "persian-gulf-asia",
        name: "Middle East - East Asia Crude Arteries",
        commodity: "Crude Petroleum & Refined Products (VLCC / ULCC)",
        annualTonnage: "680 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          // Persian Gulf Terminals
          [48.6, 29.2],  // Mina Al-Ahmadi (Kuwait)
          [50.2, 27.1],  // Ras Tanura (Saudi Arabia)
          [52.0, 25.5],  // Das Island
          // Strait of Hormuz
          [55.8, 26.2],
          [56.45, 26.55], // Hormuz Chokepoint
          [57.2, 25.8],
          // Gulf of Oman
          [59.5, 24.2],
          [62.0, 22.5],
          // North Arabian Sea to India South
          [67.0, 17.5],
          [72.0, 13.0],
          [76.0, 8.5],
          // Sri Lanka Southern Transit
          [80.5, 5.7],   // Dondra Head
          [85.0, 5.8],
          [91.0, 5.8],
          // Northern Malacca Strait Entry
          [95.3, 5.95],  // Sabang
          [98.7, 5.3],   // Penang
          [100.1, 4.0],  // One Fathom Bank
          [102.1, 2.15], // Malacca
          [103.8, 1.25], // Singapore Strait
          // South China Sea Main Tanker Route
          [105.5, 2.5],
          [109.0, 6.5],
          [113.0, 12.0],
          [116.5, 17.5],
          // Taiwan Strait & East China Sea
          [119.8, 24.5],
          [124.0, 28.5],
          [128.5, 31.5],
          // Osumi Strait / Tokara Islands to Tokyo Bay
          [131.0, 30.8],
          [135.0, 32.5],
          [138.5, 34.3],
          [139.75, 35.35], // Tokyo Bay Tanker Anchorage
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 3A. Trans-Pacific Great Circle - West Segment (East Asia -> 180° Dateline)
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "transpacific-west",
      properties: {
        id: "transpacific-west",
        name: "Trans-Pacific Great Circle (Asia Corridor)",
        commodity: "Manufactured Goods, Technology & Automotive",
        annualTonnage: "850 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          [122.1, 31.1], // Shanghai
          [129.0, 35.1], // Busan (Korea)
          [131.5, 34.0], // Kanmon Strait
          [139.8, 35.3], // Tokyo Bay
          [142.5, 36.5], // Pacific Outbound
          [148.0, 40.0],
          [155.0, 43.5], // South of Kuril Islands
          [165.0, 47.0], // North Pacific Basin
          [173.0, 49.0],
          [180.0, 50.2], // Antimeridian Boundary East
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 3B. Trans-Pacific Great Circle - East Segment (-180° Dateline -> US West)
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "transpacific-east",
      properties: {
        id: "transpacific-east",
        name: "Trans-Pacific Great Circle (Americas Corridor)",
        commodity: "Manufactured Goods, Technology & Automotive",
        annualTonnage: "850 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          [-180.0, 50.2], // Antimeridian Boundary West
          [-172.0, 50.8], // South of Aleutians
          [-160.0, 50.5],
          [-148.0, 49.0], // Gulf of Alaska Offshore
          [-135.0, 46.0],
          [-128.0, 43.5], // Pacific Northwest Offshore
          [-124.8, 40.0], // Off Cape Mendocino
          [-122.6, 37.6], // San Francisco Bay Approach
          [-119.5, 34.0], // Santa Barbara Channel
          [-118.25, 33.7], // Los Angeles & Long Beach Harbour
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 4. Cape of Good Hope Mega Detour (Asia - Europe Alternative Route)
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "cape-route",
      properties: {
        id: "cape-route",
        name: "Cape of Good Hope Oceanic Route",
        commodity: "Diverted Bulk Cargo, VLCCs & Ultra Large Container Vessels",
        annualTonnage: "550 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          // Singapore Outbound via Sunda / Malacca
          [103.8, 1.25],
          [102.0, -1.0],
          [105.5, -5.8],  // Sunda Strait
          [104.0, -7.5],  // Indian Ocean Deep
          // Southern Indian Ocean Great Circle Passage
          [90.0, -15.0],
          [75.0, -22.0],
          [55.0, -28.0],  // South of Madagascar
          [35.0, -32.5],  // Agulhas Current Artery
          [28.0, -34.5],
          // Cape of Good Hope & Cape Agulhas Rounding
          [20.0, -35.2],  // Cape Agulhas
          [18.48, -34.5], // Cape of Good Hope Chokepoint
          [16.0, -32.0],
          // South Atlantic Ocean Highway
          [10.0, -22.0],
          [0.0, -10.0],   // Equatorial Atlantic
          [-12.0, 2.0],
          [-18.0, 14.0],  // West Africa Offshore (Dakar approach)
          [-19.0, 23.0],
          [-14.0, 31.0],  // Canaries Passage
          [-9.6, 36.8],   // Cape St. Vincent
          [-9.4, 43.5],   // Finisterre
          [-5.0, 48.4],   // Ushant
          [1.4, 51.0],    // Dover Strait
          [4.1, 51.95],   // Rotterdam
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 5. Trans-Atlantic Northern Trade Artery (North America - Europe)
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "transatlantic",
      properties: {
        id: "transatlantic",
        name: "North Atlantic Trade Artery",
        commodity: "High-value Chemicals, Capital Equipment & Automotive",
        annualTonnage: "420 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          // US East Coast Hubs
          [-74.0, 40.5],  // New York / New Jersey
          [-71.0, 41.0],  // Off Nantucket
          [-65.0, 42.5],  // Gulf of Maine Deep
          [-58.0, 43.5],  // Nova Scotia Offshore
          [-48.0, 46.0],  // Grand Banks
          // North Atlantic Shipping Lanes
          [-38.0, 48.5],
          [-25.0, 50.0],  // Mid-Atlantic
          [-15.0, 50.5],
          [-6.5, 49.8],   // Western Approaches (Land's End)
          [-3.0, 49.6],   // English Channel
          [1.4, 51.0],    // Dover Strait
          [4.1, 51.95],   // Rotterdam
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 6A. Panama Canal Trans-Oceanic Route - Americas Segment
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "panama-route-americas",
      properties: {
        id: "panama-route-americas",
        name: "Panama Canal Transit (Americas Corridor)",
        commodity: "US Gulf LNG, Grains & Industrial Commodities",
        annualTonnage: "310 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          // US Gulf Coast Energy Hub
          [-94.8, 29.3],  // Galveston / Houston Ship Channel
          [-89.5, 27.5],  // Mississippi Delta Offshore
          [-85.0, 23.5],  // Straits of Florida Entry
          [-82.5, 21.8],  // Yucatan Passage
          [-80.5, 15.0],  // Caribbean Deep
          [-79.9, 9.3],   // Colon / Cristobal (Atlantic Canal Entrance)
          [-79.9, 9.1],   // Panama Canal Locks (Gatun Lake)
          [-79.55, 8.95], // Balboa (Pacific Canal Exit)
          // Pacific Ocean Highway
          [-83.0, 6.0],   // Gulf of Panama Exit
          [-95.0, 4.0],
          [-115.0, 6.5],  // Clipperton Deep
          [-135.0, 9.5],
          [-155.0, 13.0], // Hawaii South Corridor
          [-170.0, 15.0],
          [-180.0, 16.5], // Antimeridian Boundary West
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 6B. Panama Canal Trans-Oceanic Route - Asia Segment
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "panama-route-asia",
      properties: {
        id: "panama-route-asia",
        name: "Panama Canal Transit (Asia Corridor)",
        commodity: "US Gulf LNG, Grains & Industrial Commodities",
        annualTonnage: "310 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          [180.0, 16.5],  // Antimeridian Boundary East
          [168.0, 18.0],
          [155.0, 19.5],  // Micronesia Deep
          [142.0, 21.0],  // Mariana Trench Crossing
          [130.0, 23.5],  // Philippine Sea
          [124.0, 25.5],  // East of Taiwan
          [122.5, 29.0],  // Zhoushan Archipelago Approach
          [122.1, 31.1],  // Shanghai & Yangtze Delta
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 7. Black Sea & Bosporus Grain/Energy Corridor
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "black-sea-corridor",
      properties: {
        id: "black-sea-corridor",
        name: "Black Sea - Mediterranean Grain & Energy Corridor",
        commodity: "Agricultural Grain, Fertilizer & Crude Petroleum",
        annualTonnage: "180 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          [37.8, 44.7],   // Novorossiysk (Crude Hub)
          [35.0, 44.2],
          [31.0, 45.0],   // Odesa Approach
          [30.2, 43.5],   // Western Black Sea
          [29.1, 41.25],  // Bosporus Northern Entrance
          [29.02, 41.05], // Bosporus Strait (Istanbul)
          [28.8, 40.9],   // Sea of Marmara
          [26.6, 40.2],   // Dardanelles Strait (Canakkale)
          [26.1, 39.9],   // Aegean Sea Exit
          [25.0, 37.5],   // Cyclades Channel
          [23.5, 36.3],   // Peloponnese South
          [16.0, 36.3],   // Junction to Mediterranean Highway
        ],
      },
    },

    // -------------------------------------------------------------------------
    // 8. Baltic Sea - North Sea Danish Straits Corridor
    // -------------------------------------------------------------------------
    {
      type: "Feature",
      id: "baltic-corridor",
      properties: {
        id: "baltic-corridor",
        name: "Baltic Sea - Danish Straits Trade Corridor",
        commodity: "Crude, Clean Petroleum Products, Metals & Forestry",
        annualTonnage: "210 Million Tons",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          [30.0, 60.0],   // St. Petersburg / Primorsk
          [27.0, 59.9],   // Gulf of Finland
          [24.0, 59.5],
          [20.5, 58.5],   // Central Baltic
          [16.0, 56.0],   // Bornholm Basin
          [12.6, 55.6],   // The Sound / Oresund
          [11.5, 56.5],   // Kattegat Channel
          [9.5, 57.8],    // Skagerrak Strait
          [6.5, 57.5],    // North Sea Entrance
          [3.5, 54.0],    // North Sea Shipping Lane
          [4.1, 51.95],   // Rotterdam
        ],
      },
    },
  ],
};
