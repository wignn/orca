# Design Document: Unified Geospatial Intelligence Map (`MAP <GO>`)

## 1. Intent & Context
Menggabungkan dua peta terpisah di ORCA Enterprise—**F4 (Macro Maps)** dan **F5 (Vessels)**—menjadi satu sistem Geospatial Intelligence terpadu (**`MAP` / Global Intelligence**). Peta ini didesain mengacu pada standar visual institusional Bloomberg Terminal (`MAP <GO>` / Commodity & Logistics Intelligence).

---

## 2. Architecture & Data Sources

### A. Basemap Engine
- **Engine**: MapLibre GL dengan worker mjs lokal yang sudah ada di codebase.
- **Style**: Vector basemap OpenFreeMap (`https://tiles.openfreemap.org/styles/fiord`), dengan fallback offline `world-countries.json`.
- **Projection & Controls**: Pan, zoom, rotasi, fit-bounds, serta koordinat mouse latitude/longitude live.

### B. Map Layers & GeoJSON Features
1. **Choke Points Layer (`chokepoints`)**:
   - 9 titik sempit logistik maritim paling strategis dunia:
     - Strait of Malacca
     - Strait of Hormuz
     - Suez Canal
     - Bab el-Mandeb (Red Sea Corridor)
     - Panama Canal
     - Bosporus & Dardanelles
     - Danish Straits
     - Cape of Good Hope
     - Taiwan Strait
   - Metadata: Throughput komoditas (juta barel/hari), persentase perdagangan global, status risiko keamanan maritim, dan negara pengendali/pembatas.
   - Tampilan visual: Ring marker amber menyala dengan label kode selat.

2. **Maritime Shipping Lanes Layer (`shipping-lanes`)**:
   - Vektor garis GeoJSON (MultiLineString) memetakan rute pelayaran internasional utama:
     - Asia–Europe Mega Highway (via Malaka, Bab el-Mandeb, Suez, Gibraltar)
     - Trans-Pacific Route (East Asia ke US West Coast)
     - Middle East Crude Tanker Arteries (Teluk Persia ke Asia Timur & Barat)
     - Trans-Atlantic Route (Eropa ke US East Coast)
     - Cape of Good Hope Detour Route (Alternatif Laut Merah)
   - Tampilan visual: Garis putus-putus biru laut/cyan (`#4aa3df`) dengan efek luminous jalur navigasi.

3. **Vessels AIS Layer (`vessels`)**:
   - Sumber: IPC Tauri `maritime_preview_snapshot` (sudah aktif di `src-tauri/src/maritime.rs`).
   - Klasifikasi warna kapal:
     - Tanker (Minyak/Gas/Kimia): Oranye / Amber (`#ff9e32`)
     - Cargo / Container: Cyan / Biru (`#00e5ff`)
     - Passenger: Hijau (`#4ade80`)
     - Tug / Support / Other: Abu-abu terang (`#e5e7eb`)
   - Search filter instan berdasarkan MMSI, nama kapal, IMO, atau call sign.

4. **Flights ADS-B Layer (`flights`)**:
   - Sumber: Backend Rust command `get_flights_snapshot` mengambil snapshot radar pesawat dari endpoint ADS-B OpenSky Network publik (`https://opensky-network.org/api/states/all`) dengan fallback caching lokal agar tidak terkena rate-limit.
   - Data per pesawat: `icao24`, `callsign`, `country`, `lon`, `lat`, `altitude_m`, `speed_knots`, `heading`, `vertical_rate`.
   - Tampilan visual: Simbol pesawat/lingkaran kuning bersayap terarah sesuai sudut kompas `heading`.

5. **Macroeconomic Choropleth Layer (`macro-overlay`)**:
   - Sumber: `world-countries.json` + `macroDataset.ts` (GDP Growth, CPI Inflation, Policy Rate, Unemployment).
   - Mengisi poligon daratan negara dengan warna gradasi transparan (opacity 0.25 - 0.35) sehingga topografi dan garis pantai tetap terlihat jelas di bawahnya.
   - Pilihan metrik makro langsung dari dropdown di toolbar.

---

## 3. UI/UX Structure & Layer Controls

### A. Top Geopolitical Toolbar
- Tombol Layer Toggle (Checkbox Buttons):
  - `[✓] VESSELS`
  - `[✓] FLIGHTS`
  - `[✓] CHOKEPOINTS`
  - `[✓] LANES`
  - `[✓] MACRO`
- Dropdown Filter Kategori Kapal: `ALL` / `TANKERS` / `CARGO` / `TUGS`.
- Dropdown Filter Metrik Makro (ketika layer Macro aktif): `GDP GROWTH` / `INFLATION (CPI)` / `POLICY RATE`.

### B. Right Inspector Dock (Contextual Intelligence Panel)
Panel detail di sebelah kanan yang beradaptasi otomatis sesuai objek yang diklik:
1. **Kapal diklik**: Menampilkan MMSI, IMO, Call sign, Tipe, SOG (Knots), COG, True Heading, Status Navigasi, Draught, Destination & ETA.
2. **Pesawat diklik**: Menampilkan Callsign, ICAO24, Registrasi Negara, Barometric Altitude (ft/m), Ground Speed (knots), Heading derajat kompas, Vertical rate.
3. **Chokepoint diklik**: Nama selat, estimasi throughput komoditas/hari, signifikansi rute, dan analisis geopolitik.
4. **Negara diklik**: Data makro ekonomi (GDP, Inflasi, Suku Bunga Bank Sentral, Unemployment).

---

## 4. Navigation Alignment
- Di `src/lib/view-navigation.ts`:
  - `F4`: **GLOBAL MAP** (`id: "macromaps"`, command: `MAP`) mengarah ke Unified Geopolitical Map ini.
  - `F5`: Mengarahkan ke view yang sama atau alias cepat navigasi (`VESSELS` -> `MAP`).
- Command Bar: Mengetik `MAP <GO>`, `GEO <GO>`, atau `VESSELS <GO>` langsung membuka workspace terpadu ini.

---

## 5. Non-Goals & Boundaries
- Tidak memerlukan subscription berbayar: OpenFreeMap bebas kunci, ADS-B OpenSky publik, dan mock/cached data untuk fallback offline.
- Tidak memperberat thread UI: Seluruh pemrosesan GeoJSON ditangani secara streaming dalam memoized MapLibre source.
