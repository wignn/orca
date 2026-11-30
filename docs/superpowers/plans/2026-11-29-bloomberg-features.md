# Bloomberg Terminal Enhancements Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement 4 core Bloomberg Terminal features in ORCA Enterprise:
1. Realtime Functional System Log (`F8` / `LOG <GO>`)
2. Settings & Preferences View (`F9` / `SET <GO>`)
3. Multi-Window Detach for Multi-Monitor Trading (`⧉ DETACH`)
4. Synthesized Terminal Audio Cues (Zero-latency Web Audio API)

**Architecture:** 
- A central high-throughput ring-buffer logger (`src/lib/logger.ts`) capturing system, WebSocket, IPC, and audio events with interactive search, filtering, and export in `F8`.
- Synthesized Web Audio API sound engine (`src/lib/audio.ts`) providing zero-latency mechanical feedback and price pulse cues without audio file assets.
- Navigation extension in `src/lib/view-navigation.ts` adding `F9 Settings` and command bar `SET` / `CONFIG`.
- Native Tauri v2 multi-window detachment (`detach_chart_window` IPC command and `DetachedChartApp.tsx`) with URL routing `?detached=chart&symbol=XYZ`.

**Tech Stack:** React 19, TypeScript, Tauri v2 Window API, Web Audio API, Zustand / useSyncExternalStore.

---

### Task 1: Synthesized Terminal Audio Engine (`src/lib/audio.ts`)

**Files:**
- Create: `src/lib/audio.ts`
- Create: `scripts/audio.test.ts`
- Modify: `src/lib/store.ts`

- [ ] **Step 1: Write test for audio configuration and sound triggers**
- [ ] **Step 2: Run test to verify it fails**
- [ ] **Step 3: Implement Web Audio synthesis functions in `src/lib/audio.ts`**
  - Synthesize click (20ms burst 800Hz->200Hz)
  - Synthesize tick blip (15ms sine 1100Hz)
  - Synthesize alert chime (dual-tone 587Hz -> 880Hz)
  - Manage mute state & volume settings with localStorage persistence
- [ ] **Step 4: Run test to verify it passes**
- [ ] **Step 5: Integrate sound cues into CommandBar submission, F-key clicks, and StatusLine speaker toggle**

---

### Task 2: Realtime Functional System Log (`src/lib/logger.ts` & `src/components/LogView.tsx`)

**Files:**
- Create: `src/lib/logger.ts`
- Create: `scripts/logger.test.ts`
- Modify: `src/components/Views.tsx`
- Modify: `src/lib/data.ts` (attach log events to socket & IPC lifecycle)

- [ ] **Step 1: Write test for logger ring buffer, filtering, and event subscriptions**
- [ ] **Step 2: Run test to verify it fails**
- [ ] **Step 3: Implement `src/lib/logger.ts` with categories (`SYSTEM`, `MARKET`, `IPC`, `AUDIO`) and level filters**
- [ ] **Step 4: Run test to verify it passes**
- [ ] **Step 5: Implement interactive `LogView` in `src/components/Views.tsx` with filter pills, auto-scroll, clear, and copy**
- [ ] **Step 6: Hook logger into WebSocket status changes and market tick intervals in `src/lib/data.ts`**

---

### Task 3: Settings & Preferences View (`F9` / `SET <GO>`)

**Files:**
- Create: `src/components/SettingsView.tsx`
- Modify: `src/lib/view-navigation.ts` (add F9 SETTINGS)
- Modify: `src/lib/store.ts` (add `settings` view)
- Modify: `src/components/TopBar.tsx` (add F9 and `SET`/`CONFIG` routing)
- Modify: `src/components/Terminal.tsx` (render `SettingsView` on `view === "settings"`)
- Modify: `src/globals.css` (settings styling)

- [ ] **Step 1: Write test for F9 navigation and SET command routing**
- [ ] **Step 2: Run test to verify it fails**
- [ ] **Step 3: Update `view-navigation.ts`, `store.ts`, `TopBar.tsx`**
- [ ] **Step 4: Build `SettingsView.tsx` with Audio Cues settings, Appearance (Pitch Black mode), Feed configuration, and Multi-Window manager**
- [ ] **Step 5: Run tests and typecheck to verify it passes**

---

### Task 4: Native Multi-Window Chart Detach (`⧉ DETACH`)

**Files:**
- Modify: `src-tauri/capabilities/default.json` (allow wildcard windows `["*"]`)
- Modify: `src-tauri/src/lib.rs` (implement `detach_chart_window`)
- Modify: `src/components/Charts.tsx` (add `⧉ DETACH` button in chart header)
- Modify: `src/App.tsx` (support `?detached=chart` standalone view)
- Create: `src/components/DetachedChart.tsx`

- [ ] **Step 1: Update Tauri capability `windows: ["*"]` and register `detach_chart_window` in Rust**
- [ ] **Step 2: Implement `DetachedChart.tsx` with independent ticker, timeframe buttons, and canvas**
- [ ] **Step 3: Wire `⧉ DETACH` button into `Charts.tsx`**
- [ ] **Step 4: Run `cargo check` and `bun test` to verify full compilation and tests pass**
