# Economic Events

The existing Monitor `MacroCalendarPanel` is expanded in place. No second calendar workspace, new provider, native command, account entitlement, or feed is introduced.

## Display and filters

- One compact filter row: exact supplied country and high/medium/low/unknown impact. Currency is shown separately; it is not used to infer a country.
- UTC schedule, country/currency, event/impact, actual, forecast, and previous. Missing fields show `—`; numeric zero and negative values are preserved.
- Event groups: Upcoming, Awaiting actual, Actual reported, Time unverified. Elapsed scheduled time alone never implies an actual has been reported.
- Unknown impact is not labelled low. Actual reported describes the presence of a provider value, not independent release verification.
- Visible/loaded counts describe the existing bounded calendar response, not comprehensive economic coverage.
- PIA calendar transport, provider source when supplied, and local receipt time are shown. Event-specific source is available in the event title tooltip. Receipt is not provider publication time or freshness certification.

## Time integrity

Numeric timestamps use epoch seconds/milliseconds; ISO timestamps require an explicit offset. Separate date/time fields require a supplied UTC/GMT/Z or numeric offset. Naive timestamps are never assigned the device timezone, date-only rows are never turned into midnight releases, and unsupported named timezones remain unverified. Original supplied scheduling text is retained in the unverified time tooltip.

All verified schedules display in UTC. This can intentionally increase the number of unverified rows when the provider omits timezone metadata. Do not silently assume a timezone to fill the screen.

## Request lifecycle

Retains the existing `pia_get_calendar` request and five-minute refresh. Filter changes do not request data. Adds manual Refresh, a single-flight guard, and retained-snapshot error messaging. Invalid response envelopes are errors, not successful empty calendars. Successful empty responses replace the previous snapshot. Effect cleanup ignores pending results and clears refresh/clock timers.

## Acceptance

- Unit tests: payload envelopes, malformed responses, timezone rules, impossible dates, seconds/milliseconds, zero/missing metrics, independent filters, sorting, and honest event phases.
- Browser fixture: four phases, previous/actual zero, filters without requests, retry, retained snapshot after provider/format errors, disabled in-flight Refresh, empty response, and containment at widths 190/260/320/390/520/800.
- Native Overview observation: `BTCUSDT_PERP` exact identity, crypto category, PIA stream price, approximate change basis, local/source timestamps, 361 Monitor bars at 15 minutes, and BINANCE orderbook were readable with genuine received data.
- Native Overview opening through accessibility brought the app to the foreground. Further GUI input was stopped. Cross-Asset/Alpha switching, calendar genuine-provider metadata, restart alert persistence, and account switching remain unverified. No alert or order was created during native observation.
- No server changes, installer publication, commit, or deployment.
