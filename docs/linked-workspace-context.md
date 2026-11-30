# Linked workspace context — local implementation

## Scope

- Monitor is the entry context when Alpha mounts. While Alpha is mounted, either store can change the shared exact symbol.
- The Monitor server catalog is the allowlist. No fuzzy aliases, suffix stripping, spot/perpetual substitution, or broker-ID substitution is performed by the link.
- Opening Alpha updates the active chart tab metadata without replacing its custom name, timeframe, indicators, drawings, or other tabs.
- Unsupported Alpha symbols do not overwrite Monitor. A mismatch banner makes the separate contexts visible.
- Monitor, the News workspace, and the Alpha news dock share an optional `all` / `symbol` filter. Default is all news. Symbol filtering uses bounded title/summary text or exact supplied symbol tags; it is not exhaustive provider coverage.
- The X/social column is not filtered and remains separately labelled. Alpha category filters still apply to its loaded article set.
- The context bar provides Monitor / Alpha / News navigation. Global Map entities are not assigned guessed market instruments.

## Unchanged

Market transport, history loading, quotas, account entitlements, production configuration, live execution, and saved multi-tab layouts are outside this change. Existing selection/subscription actions are reused, not replaced. No new network endpoint or polling loop was added.

## Instrument inspector and alerts

- `INSPECTOR / ALERTS` opens a non-modal panel shared across workspace navigation. Escape closes it and restores focus.
- Facts show the exact instrument, explicitly labelled Monitor history/book metadata, Alpha timeframe when relevant, and up to three text-matched loaded headlines. Unknown sources stay unknown.
- Alert storage is reused from Alpha. `ensureTauriApi` single-flights bridge creation so opening Inspector and Alpha cannot initialize competing providers/databases/native tick channels.
- Alerts default to the current exact instrument; All instruments remains available. New drafts capture the current symbol as read-only. Chart changes do not retarget an open draft or saved alert.
- Invalid/non-finite targets are rejected at the store boundary as well as the form. Failed saves never add an in-memory alert.
- After first opening Inspector, received Monitor `last` ticks are evaluated using the existing alert store while the authenticated shell lives. Alpha/Heatmap continue to evaluate their own quote stream. No extra instrument subscriptions were added.
- These are local-device alerts, **not account-isolated** and not server/background notifications. Closing the app stops evaluation. Instruments without incoming quotes may not be monitored. No guaranteed all-instrument monitoring is claimed.
- Global Map remains unlinked to guessed assets.

## Verification

- `bun test scripts`: includes linking lifecycle, reverse changes, exact IDs, unsupported symbols, bounded news matching, alert validation and mocked persistence/evaluation.
- `bun run build`: TypeScript and production Vite build passed. Dependency annotation, mixed import, and large chunk warnings remain.
- Native authenticated runtime and installer were not tested or rebuilt in this change.
- Browser smoke test of actual React components with a mocked alert API passed: draft retained its original symbol across chart changes, save used the shared store, a matching Monitor tick triggered the alert, Escape closed the panel, symbol-news navigation worked, and the panel stayed within a 390px viewport. This does not test SQLite/native persistence or real authentication.

## Native acceptance checklist

1. Select XAUUSD in Monitor, then open Alpha. Confirm chart and active chart tab show XAUUSD while the existing Alpha timeframe remains unchanged.
2. Select another catalog symbol in Alpha. Open Monitor and confirm chart/book/tape context follows through the existing selection action.
3. Compare exact spot/perpetual IDs. They must remain separate instruments, with no silent alias mapping.
4. Switch Alpha chart tabs and confirm Monitor follows the selected tab's instrument, without altering inactive tabs.
5. Select TEXT MATCH in any news panel. Confirm the same scope is used in the other news panels, and unmatched feeds provide an ALL NEWS escape path.
6. Return to ALL NEWS. Confirm the loaded feed is restored without a new fetch caused by the filter.
7. Select an Alpha-only instrument, if available. Confirm the mismatch banner appears and Monitor is not silently assigned another instrument.
8. Switch Monitor symbols while Alpha is closed, then reopen Alpha. Confirm the latest Monitor symbol wins and no duplicate listeners accumulate.
9. Open Inspector, create a draft, change chart symbol before saving, and confirm the draft stays on its original instrument. Confirm current-symbol scope hides it on the other instrument and All instruments shows it.
10. Verify saved alert persistence after a native restart, local-only privacy expectations on a shared device, and trigger behavior with actual feed quotes. Do not promise server-side delivery or monitoring of unsubscribed instruments.
