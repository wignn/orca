# Private Research preview

## Scope and access

- Local desktop source only. No feed transport, quota, server, account-tier, history-storage or production configuration changes.
- Research appears in `LINK A` after sign-in only when the existing analytics probe and the new native `private_research_enabled` probe both succeed for the same authenticated profile object. F1–F8 are unchanged.
- The new probe requires the process environment variable `ORCA_PRIVATE_RESEARCH=1`. It is unset/off by default. This work does not set it or enable the feature on any device.
- `private_analytics_run` independently rejects `kind: research` without that opt-in, before reading credentials or requesting history. Frontend hiding is not the only check.
- This is a local preview switch, **not a server-enforced customer entitlement**. The existing `private_analytics_enabled` currently returns `true`; legacy scan/correlation access is unchanged. A customer rollout needs a separately approved entitlement policy and native authenticated acceptance.

## Workflow

Choose Research from linked context, select an exact catalog benchmark, inspect Watchlist scan / Relative strength / Correlation / Coverage, then select an instrument to open it in Alpha. The existing exact-symbol selection action is reused; no order is created. No guessed spot/perpetual/broker aliases or Global Map associations.

The benchmark is first in the request, the active instrument is reserved next, then eligible unique active watchlist instruments. Maximum 30 including benchmark and active instrument. Omitted count is explicit. Benchmark preference reuses the existing device-local key, not account storage.

One manual-refresh snapshot serves all four sections. Context changes invalidate prior results immediately and schedule a serialized request. Switching sections causes no extra history requests. Stale queued requests are skipped; responses after unmount/account/context changes are not published. No new polling is added.

## Methods and coverage

- Source remains authenticated PIA catalog/history with the existing 64-bar history cap, bounds and request timeout. Research computes natively, bypassing optional external workers so an older worker cannot silently supply an incompatible contract.
- Scan reuses existing latest-close versus prior-close return, previous-20-bar volume baseline and breakout. Instruments may have different latest dates; this is not a common-window ranking. Volume basis is not certified by this legacy analytics path, and the UI says so.
- Relative strength uses benchmark closes within the last 30 calendar days, excluding open daily candles. At least 11 benchmark closes and a last close no more than three days old are required. Start/end are displayed as actual close timestamps in UTC.
- Every ranked instrument must have exactly the same close timestamps and observation set between those benchmark endpoints, with no partial-history flag. Missing/shifted/extra observations produce N/A. No interpolation, calendar bridging or pair-specific ranking windows.
- Price return = `100 * (last / first - 1)`. Excess = instrument return minus benchmark return, in percentage points. This is not a ratio, total return, FX conversion, risk adjustment or buy/sell signal.
- Correlation reuses existing Pearson daily-return logic: date-binned consecutive daily intervals, at least 10 matched samples, 30-day lookback or 60-day fallback for each pair. Source sessions can differ; this is not proof of synchronous exchange closes. Each pair's lookback and samples are shown; coefficients across different windows are not an equivalent-period ranking.
- Coverage shows available loaded bars, scan status, 30-day closes and first/last 30-day close timestamps. N/A stays missing, never zero. A common observation set does not certify complete exchange history.

## Validation and outstanding acceptance

- Frontend unit tests cover exact IDs, request ordering, symbol limits/omitted counts, invalid symbols and missing-value formatting.
- Rust tests cover opt-in and limits, common-window excess return, missing intermediate closes, shifted sessions, partial/stale/empty benchmark histories.
- Browser smoke uses the actual React component and a mocked Tauri invoke bridge. Covers four sections without extra requests, separate spot/perpetual IDs, N/A, Alpha navigation, denied gate, error retry, account-result isolation and 390px overflow containment.
- Full native test executable compiled, but Windows failed to load it with `0xc0000139` / `STATUS_ENTRYPOINT_NOT_FOUND`. An isolated temporary Rust harness extracts the actual calculation functions/tests without Tauri DLL imports; this does not replace a native runtime test.
- Final local results: `bun test scripts` **57 passed, 296 assertions, 15 files**; `bun run build` passed; isolated Rust harness **6 passed**; mocked-component browser smoke passed with **no JavaScript errors**. Existing Vite annotation/mixed-import/large-chunk warnings remain.
- Before customer use: confirm disabled Research on a clean install; enable only on an approved internal device; exercise sign-out/account switch, genuine PIA history boundaries and sparse data, Alpha navigation/timeframe/tab preservation and access denial. No installer was rebuilt or published.
