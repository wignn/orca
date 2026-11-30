# Unified Geospatial Intelligence Map Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Unify Maritime Vessel Tracking and Macro Maps into a single high-performance Geospatial Intelligence Workspace (`MAP <GO>`) with distinct vessel category color coding, strategic maritime chokepoints, shipping lanes, live ADS-B flight radar, and transparent macroeconomic choropleths.

**Architecture:**
- Built on MapLibre GL vector basemap (`OpenFreeMap` dark `fiord` style with offline vector fallback).
- Categorized vessel color-coding: Tanker (`#ff6b35` amber-orange), Cargo (`#00e5ff` cyan), Passenger (`#4ade80` emerald), Fishing (`#facc15` yellow), Tug/Special (`#c084fc` purple), Other (`#94a3b8` slate).
- Curated GeoJSON vector sources for 9 Global Maritime Choke Points and Major Shipping Lanes.
- Backend flight tracking via OpenSky Network ADS-B feed with caching & offline radar fallback.
- Layer switcher toolbar (`VESSELS`, `FLIGHTS`, `CHOKEPOINTS`, `LANES`, `MACRO`) with dynamic context-aware right inspector.

**Tech Stack:** React 19, TypeScript, MapLibre GL, Rust/Tauri v2, Bun.

**Spec:** `docs/superpowers/specs/2026-11-29-unified-geoint-map-design.md`

---

### Task 1: Maritime Classification, Choke Points & Shipping Lanes Data

**Files:**
- Modify: `src/components/maritime/model.ts` (add vessel color mapping and category grouping)
- Create: `src/components/maritime/chokepoints.ts` (9 global chokepoints GeoJSON & metadata)
- Create: `src/components/maritime/shippingLanes.ts` (Major shipping routes MultiLineString GeoJSON)
- Create: `scripts/geoint.test.ts`

- [ ] **Step 1: Write tests for vessel color mapping, chokepoint geometries, and shipping route definitions**
- [ ] **Step 2: Run test to verify it fails**
- [ ] **Step 3: Implement `vesselCategoryColor` and category resolver in `src/components/maritime/model.ts`**
- [ ] **Step 4: Implement `CHOKEPOINTS_GEOJSON` in `src/components/maritime/chokepoints.ts`**
- [ ] **Step 5: Implement `SHIPPING_LANES_GEOJSON` in `src/components/maritime/shippingLanes.ts`**
- [ ] **Step 6: Run test to verify it passes**

---

### Task 2: Backend ADS-B Flight Radar Service & IPC

**Files:**
- Create: `src-tauri/src/flights.rs` (OpenSky Network fetcher with TTL cache & realistic radar snapshot)
- Modify: `src-tauri/src/lib.rs` (register `get_flights_snapshot` command)
- Modify: `scripts/geoint.test.ts` (add flight data parsing tests)

- [ ] **Step 1: Write test for flight data normalization**
- [ ] **Step 2: Implement `get_flights_snapshot` in `src-tauri/src/flights.rs`**
- [ ] **Step 3: Register `get_flights_snapshot` in `src-tauri/src/lib.rs`**
- [ ] **Step 4: Verify with `cargo check` and tests**

---

### Task 5: MapLibre Multi-Layer Compositor & Distinct Vessel Colors

**Files:**
- Modify: `src/components/maritime/VesselChart.tsx`
  - Add `vessels` layer with match expression for type colors (`#ff6b35` Tanker, `#00e5ff` Cargo, etc.)
  - Add `chokepoints` layer (rings & glowing labels)
  - Add `shipping-lanes` layer (dashed cyan navigation line)
  - Add `flights` layer (aircraft symbols rotated by heading)
  - Add `macro-choropleth` layer (transparent country fill based on metric)
  - Add click listeners for all entity types

- [ ] **Step 1: Implement layer definitions and color match expressions in `VesselChart.tsx`**
- [ ] **Step 2: Hook interactive click events and cursor pointer changes**

---

### Task 4: Unified Geopolitical Workspace (`VesselMap.tsx`) & Navigation Alignment

**Files:**
- Modify: `src/components/maritime/VesselMap.tsx`
  - Add filter toolbar for layer toggles: `VESSELS`, `FLIGHTS`, `CHOKEPOINTS`, `LANES`, `MACRO`
  - Add vessel category filter pills: `ALL`, `TANKERS`, `CARGO`, `PASSENGER`, `FISHING`, `TUGS`
  - Add Macro metric selector: `GDP GROWTH`, `INFLATION`, `POLICY RATE`
  - Implement Contextual Right Inspector (Vessel Details, Flight Radar, Chokepoint Brief, Macro Country Profile)
- Modify: `src/lib/view-navigation.ts` (Map `F4` & `F5` to unified view)
- Modify: `src/components/Terminal.tsx` (Render unified map for `macromaps` & `valid`)

- [ ] **Step 1: Wire filter toolbar and contextual inspector in `VesselMap.tsx`**
- [ ] **Step 2: Align navigation routes in `view-navigation.ts` and `Terminal.tsx`**
- [ ] **Step 3: Run full verification test suite `bun test` and `tsc --noEmit`**
