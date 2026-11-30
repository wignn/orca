# Monitor realtime status

`MON` LIVE/OFFLINE describes the PIA WebSocket transport, not whether retained or
HTTP snapshot prices exist. TradingView Treasury is an independent external feed.

The old frontend invoked `pia_start_realtime` before registering its listeners.
Additionally, an already-running native stream returned without replaying status.
A reload/HMR could therefore receive ticks while retaining default `connected:false`.

Fix:

- Register both status/data listeners before invoking start/reattach.
- Retain and replay the latest actual native status on an already-running stream.
- Emit disconnected on clean stream closure, not only on errors.
- Clean listener registrations even when setup completes after unmount; surface
  registration/start errors rather than silently leaving the badge unchanged.
- Keep the OFFLINE label when the actual socket is disconnected. Do not infer
  connectivity from snapshot prices, cached values, or the TradingView connection.

The badge tooltip explains the distinction. Tests cover listener startup ordering,
late registration cleanup, and startup/registration failure handling. Native GUI
reload/reconnection acceptance remains separate from compilation/unit validation.
