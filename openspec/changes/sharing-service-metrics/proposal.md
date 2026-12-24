# Proposal

## Why

Whoever runs a sharing service, the built-in one included, cannot see from it whether it is used or by how many people. The log says when rooms open and how many viewers join, but its numbers reset on every restart, rooms are not sessions (one session opens several rooms as it replaces its code), and there is nothing to graph. Prometheus metrics give a monitoring system totals that survive restarts and live counts it can chart, without adding anything that identifies a session or a person.

## What Changes

- The server can serve usage metrics in the Prometheus text format at `/metrics`, on a separate address set by `SPECDECK_METRICS_LISTEN`. Unset, it serves none. The main listener never serves `/metrics`.
- Metrics: sharing sessions started and how long they lasted, rooms opened, viewer joins, TURN credentials handed out, refusals by reason, and the rooms, hosts, viewers and connections open now, plus the version.
- A session is a host connection whose first room was opened fresh; replacing its code or taking its room back with its claim does not start another.
- Like the log, the metrics hold numbers and fixed reasons only: no room ids, codes, claims, connection ids or addresses.
- Self-host docs, the Compose file and the Kubernetes manifest show how to turn it on and keep it off the public network. The security docs say what the metrics hold and that the built-in service keeps them on separate monitoring for 30 days.

## Capabilities

### New Capabilities

- `sharing-service-metrics`: the server's usage metrics: where they are served, what they count, and what they never hold.

### Modified Capabilities

- `sharing-service-logging`: the security documentation requirement also covers the metrics.

## Impact

- `crates/server`: a `metrics` module, counters in the service's state, `metrics_router`, `SPECDECK_METRICS_LISTEN` in `main.rs`; tests in `tests/metrics.rs` and `tests/web.rs`.
- Docs: `self-host/configuration.md`, `self-host/docker-compose.md`, `self-host/kubernetes.md`, `security/sharing-service.md`.
- Deploy: `deploy/compose/compose.yaml`, `deploy/k8s/base/server.yaml`, `deploy/k8s/README.md` (commented out; off by default).
