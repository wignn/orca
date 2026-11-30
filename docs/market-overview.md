# Instrument Overview and Cross-Asset Monitor

## Entry points

- `OVERVIEW / ALERTS` in LINK A extends the existing Inspector. It retains related loaded headlines, symbol-news navigation, device-local alerts, Escape close, and focus restoration.
- Monitor's left panel has `Watchlist` / `Cross-Asset` switches. Cross-Asset replaces the old hard-coded benchmark table; it does not introduce another workspace or change F1–F8.
- Cross-Asset instrument buttons use existing exact-ID `selectSymbol`. Selecting a row changes the linked chart instrument and uses the existing active-instrument subscription/history behavior. Merely opening or resizing either panel makes no data requests.

## Data and identity

- `loadMonitor` retains all catalog-matched price response rows in `mon.crossAssetRows`; the existing watchlist remains capped at 80. No new price request is added.
- Categories, names, and precision come from Monitor's actual catalog. Unknown categories stay unclassified. Spot/perpetual/broker identifiers remain separate. No symbol parsing, venue inference, currency inference, or Global Map associations are introduced.
- Cross-Asset shows the first three received instruments in each catalog category, preserving Monitor's existing priority/activity order within a category. Counts show displayed/received instruments, not complete catalog or market coverage. This is a compact sample, not a recommendation or synchronized ranking.
- US10Y remains a separate external rates observation from the existing TradingView-backed request. It is not linked to a catalog symbol, and its unspecified-period percentage change is not shown.
- Overview shows last received price, bid/ask/spread when supplied, catalog metadata, price provenance, matching Monitor history, book venue/event time, news, and alerts. Contract, venue, quote currency, and trading-session metadata remain explicitly unavailable rather than inferred.

## Observation integrity

- Local receipt time is recorded when existing Monitor snapshots/ticks arrive. It is labelled `Received`, never source event time or proof of freshness. Unknown source times remain unknown; no live/fresh assertion is made.
- Stream ticks record a source event time only from supplied `trade_time_ms` / `timestamp_ms` fields. Existing `ts` may be estimated, so the new panels do not treat it as an authoritative event time.
- When both receipt times exist, a newer snapshot takes precedence over an older cached tick. A tick does not borrow percentage change, source, or observation time from an older price snapshot.
- `change_24h_pct` / `pct24h` are labelled `Provider 24h`; generic `change_pct` is labelled `Provider period unspecified`. Existing locally cached hourly-baseline calculations are labelled approximate. No extra history requests are issued by these panels; no exact-period claim is made for that approximate baseline.
- Missing, blank, non-finite, and non-positive prices show N/A. A genuine zero percentage change remains valid. No synchronized cross-market comparison is implied.

## Scope and validation

- No server, account enforcement, entitlement, quota, transport policy, historical storage, or cTrader subscription-policy changes. Research remains separately opted in and off by default. No installer publication or deployment.
- `scripts/market-overview.test.ts` covers exact identities, group limits/counts, missing metrics, quote precedence, percentage basis, and UTC/missing timestamps.
- Browser fixture smoke covers exact spot/perpetual selection, no opening/resize requests, missing price, unspecified-period changes, frozen alert-draft identity, symbol-news navigation, Escape/focus restoration, and containment at 260/320/390/800/1280 px.
- Browser smoke uses fixture data and mocked native commands, not live-feed acceptance. Native acceptance with genuine catalog/history, restart persistence, real alert triggers, and account switching remains outstanding. No Rust source changes are required for these panels.

### Linked workflow regression pass

- Browser integration using actual Cross-Asset, Overview, AlphaWorkspace, LINK A and
  Zustand stores passed exact spot/perpetual navigation, independent Monitor/Alpha
  timeframes, retained inactive chart tabs/custom names, retained non-chart active
  tab, and unknown-provider mismatch without alias substitution.
- Re-entering Alpha with an unchanged symbol did not issue duplicate symbol
  subscriptions. Opening Overview did not add data requests in the fixture.
- A late partial Alpha catalog reproduced a context-loss bug: `fetchSymbols` selected
  the first catalog row when the current exact symbol was absent; the link then
  propagated that unwanted replacement into Monitor. Catalog refresh now retains
  any existing selection and initializes from the first row only when none exists.
  The same browser reproduction passes after the fix.
- `catalog-selection.test.ts` and the linked-context late-refresh test cover this
  regression without inferring aliases or removing instruments from either catalog.
- Browser transport was mocked and the Alpha chart renderer was replaced with a
  state probe. This validates component/store linking and subscription calls, not
  native renderer history-request counts or long-running live acceptance.
