# Design

## Context

The service already counts what it does for its log (`crates/server/src/log.rs`), as numbers and enums only. The built-in service runs on a VM whose public URL is a Cloudflare Tunnel to port 8080, so anything served on the main listener is public. The design and its approaches are written up in `docs/superpowers/specs/2026-12-24-server-metrics-design.md`.

## Decisions

1. **A separate listener, off by default.** `/metrics` is served only on `SPECDECK_METRICS_LISTEN`. The main router has no `/metrics` route, with or without the web viewer, so a proxy or tunnel in front of 8080 cannot expose it by accident. The address is bound before the service starts; one that cannot be bound stops the service with an error instead of leaving it running without metrics.
2. **A session is a host connection.** Rooms overcount sessions: the app holds a rejoin room and its code's room, and opens another each time it replaces the code. A connection that opens its first room fresh starts a session; one that takes a room over with its claim carries on that room's session. A host away longer than the hold time comes back as a new session; that over-count is accepted, as it needs no protocol change and no identifier.
3. **One session length sample per session.** Each session has an id that its rooms and the connections that take them over carry. When a host connection ends or a kept room's hold ends, the session's length (from its first room until its host left) goes into a histogram (buckets 1 min to 8 h), but only once no room and no host connection belongs to it any more. So a host that reconnects adds one sample, not one per connection.
4. **Counters under the existing lock.** The counters live in the service's state next to what the log reads, incremented where the log's events are emitted. Gauges are read from that state when the metrics are asked for. No new crate: the text format is written by hand.
5. **No identifiers.** Labels take only fixed values (`kind`: `peer`/`room`; `reason`: the log's refusal reasons). A test sends the logging privacy test's markers and checks none reach the metrics.

## Risks

- Viewer joins count reconnects; their help text and the docs say so. "People watching" comes from the live gauge.
- Counters reset on restart; Prometheus' `increase()` handles that.
