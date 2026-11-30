# Monitor lower dashboard

The six lower Monitor panels share an independent grid in `MonitorDashboard`.
Upper chart/watchlist column proportions no longer control lower panel widths.

- Above 1200px: equal quarter-width sentiment and pulse panels, half-width calendar;
  half-width scan, quarter-width correlation and liquidity below.
- From 761px to 1200px: sentiment/pulse side by side, full-width calendar and scan,
  correlation/liquidity side by side.
- At 760px and below: one column, bounded calendar/scan scroll surfaces.
- Headers have a consistent height, numerical columns remain right aligned, and
  calendar event names wrap without the former two-line clipping limit.
- Redundant currency labels are omitted only when identical to the country label.
  Scan and correlation diagnostics retain exact spot/perpetual provider IDs.
- Liquidity uses a two-by-two metric layout. Correlation selection, result and
  coverage diagnostics have separate visual hierarchy; unavailable data stays N/A.

No acquisition, refresh intervals, analytics calculations, account restrictions or
order behavior changed.

## Market Movers and Market Breadth replacement

The lower Scan and Correlation slots now mount `MarketMoversPanel`, not
`MonitorAnalyticsPanel`. Existing private analytics implementation is retained but
is no longer requested by opening Monitor. No new data acquisition is added.

- Movers shows up to five positive and five negative provider 24h changes, with
  exact provider IDs, last price and signed percentage. Symbol buttons call the
  existing `selectSymbol` path; there are no order actions.
- One category selector drives both panels. The initial category follows the
  selected instrument when loaded; explicit category selection survives partial
  catalog/snapshot refresh without silently selecting another category.
- Inputs use the existing complete catalog-matched snapshot rows, falling back to
  watchlist rows only if the complete field is absent. No cross-category ranking.
- Both panels use the same deduplicated exact-symbol sample. Valid positive price,
  finite explicit `Provider 24h` change and receipt age within five minutes are
  required. Unknown periods, approximate hourly baselines and invalid metrics are
  excluded, never treated as unchanged. Receipt age is not proof of source freshness.
- The footer states the receipt limit and missing/old coverage. These are loaded
  universe snapshots, not full exchange breadth or synchronized live rankings.
- Empty breadth displays dashes, not a misleading zero-percent market reading.
- Existing private Correlation has not been moved into or enabled in Research.

Validation: 80 tests / 445 assertions passed; production build passed with existing
dependency annotation, mixed-import and bundle-size warnings. Actual components
with mocked native transport passed shared-category filtering, denominator counts,
approximate/old exclusions, exact perpetual selection, no filter requests, no
private analytics requests, retained explicit category and empty-data handling.
The six responsive viewport checks passed again for the replacement panels.

## Validation

Headless browser checks mounted the actual dashboard and panels inside `.grid-mon`
with mocked native responses at 1920, 1440, 1280, 1100, 768 and 390px. All six panels
had non-overlapping bounds, uniform headers and no horizontal overflow. Event
titles were not vertically clipped. Country/impact controls remain available;
impact filtering and distinct spot/perpetual scan labels passed. Screenshots were
reviewed at desktop and mobile widths. This is layout/component evidence, not
live-feed or full native desktop acceptance.
