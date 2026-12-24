# Sharing service usage metrics: design

Date: 2026-12-24. Status: awaiting approval.

## Why

Nick pays for the hosted sharing service (`specdeck.hartj.es`, on the Hetzner VM `hz-cloud-01`) and
cannot see whether it is used or by how many people. The server already knows its load, but only
writes it to the log (`service.stats` every 5 minutes, `room.opened`, `peer.joined`, ...), and those
numbers reset on restart and are not on any dashboard. Goal: a Grafana dashboard that answers
"is it used, and how much" at a glance, from numbers that keep the service's privacy promise.

## Goals

- The server exposes usage metrics in the Prometheus text format on `/metrics`.
- Total sharing sessions as a counter, so Mimir keeps a total across restarts (Mimir keeps 30 days;
  that window is enough, an all-time total is not needed).
- "How many people": people sharing (hosts) and people watching (viewers) right now, and how many
  viewers joined in total. Daily peaks and daily totals come from PromQL, not from the server.
- A Grafana dashboard for these, in the existing observability stack.
- The metrics are reachable only from the monitoring network, never through the public URL.
- Both deployments the repo ships (`deploy/compose`, `deploy/k8s`) and the self-host docs explain
  how to turn the metrics on.

## Non-goals

- Unique users (per day or ever). The server has no accounts and, by the `sharing-service-logging`
  spec, keeps no addresses or ids. Counting distinct people would need a fingerprint; we do not.
  Hosts and viewers *right now* are the proxy for "how many people".
- Moving the observability stack to `homelab-n100-04` (planned separately in the scraper repo).
- TURN relay bandwidth from coturn: worth a follow-up panel, not part of this change.
- Alerting.

## Anti-goals (a failure even if it works)

- Any label or value that carries a room id, invite code, connection id, address, or anything a
  person could be singled out by. Labels are limited to fixed enums (e.g. refusal reason).
- `/metrics` readable from the internet. On `hz-cloud-01` the Cloudflare tunnel publishes all of
  port 8080, so `/metrics` must not be served on the main listener.
- A legal/consent banner. Aggregate counts are not personal data; the security documentation is
  updated instead (the logging spec already requires it to say what the server keeps).

## Constraints

- `crates/server/src/log.rs` is today the only place that records events; it takes numbers and
  enums, never text. The metrics follow the same rule.
- The server is axum 0.8 + tokio. A dependency-update branch is in flight on the same
  `Cargo.toml`s; expect a rebase.
- Monitoring: Alloy in the observability stack (Dealdodo/scraper, `infra/observability/`,
  deployed by doco-cd with docker compose on `homelab-um773-01`) scrapes over the tailnet and
  remote-writes to Mimir; Grafana reads Mimir. It already scrapes `hz-cloud-01`'s node_exporter at
  `100.108.106.96:9100`. Dashboards are provisioned from files (`infra/observability/dashboards/`).
- `hz-cloud-01` runs the server with NixOS `oci-containers` (podman), published on
  `127.0.0.1:8080` only (nixos-config `hosts/hz-cloud-01/specdeck.nix`). Its firewall does not
  trust `tailscale0`; ports are opened there explicitly, as for 9100.

## Approaches considered

1. **`/metrics` endpoint, scraped by Alloy into Mimir, shown in Grafana.** Exact counters that
   survive restarts (PromQL `increase()` handles resets), live gauges, the standard stack already
   in place. Costs a small Rust change and three PRs. **Chosen.**
2. **No server change: ship the existing log lines to Loki and count them.** Works today, but the
   live numbers are only as fresh as `service.stats` (5 min, and skipped when unchanged), and the
   totals depend on log retention and LogQL counting. Rejected: rougher numbers for no real saving.
3. **Self-hosted Prometheus + Grafana next to the server, or Grafana Cloud.** Rejected: a Grafana
   with Mimir already exists in the homelab.

## Design

### What a "session" is

One sharing session in the app opens several rooms: its rejoin room, its code's room, and a new
room each time the code is replaced (new code, a viewer kicked, `InUse`); see `MAX_ROOMS_PER_HOST`
in `crates/server/src/lib.rs` and `rotate_code`/`replace_code` in `crates/core/src/sharing.rs`. So
rooms opened is about 2x the number of sessions or more, and room lifetimes are cut short by
rotation. Counting rooms would overstate use.

**A session is a host connection**: a connection that opens its first room as a fresh room
(not by reclaiming one with its claim). A host that drops and comes back reclaims its rooms, so
the reconnect is not a new session. A host away longer than the room hold (5 min) comes back as a
new session; that over-count is accepted. This needs no protocol change and does not look at
claims beyond what the server already does. (Decided by Nick.)

Viewers: `peer_joined` fires again on every viewer reconnect (network blip, rejoin room, new code),
so viewer joins count joins, not people. The dashboard labels them "viewer joins (reconnects
included)"; "people watching" comes from the live gauge and its daily peak.

### Server (`crates/server`, this repo)

- New setting `SPECDECK_METRICS_LISTEN` (e.g. `0.0.0.0:9464`). Unset (default): no metrics
  listener at all. Set: a second axum listener serving only `GET /metrics`. The main listener
  never serves `/metrics`.
- Metrics (all prefixed `specdeck_`):

  | Metric | Type | Meaning |
  |---|---|---|
  | `specdeck_sessions_started_total` | counter | Sharing sessions started (host connections, as defined above) |
  | `specdeck_session_duration_seconds` | histogram | How long sessions lasted, one sample per session (when its last room is gone) |
  | `specdeck_rooms_opened_total` | counter | Rooms opened (diagnostic; includes code rotation) |
  | `specdeck_viewer_joins_total` | counter | Viewer joins, reconnects included |
  | `specdeck_rooms` | gauge | Rooms open or held now |
  | `specdeck_hosts` | gauge | Connections hosting at least one room now ("people sharing") |
  | `specdeck_viewers` | gauge | Viewers connected now ("people watching") |
  | `specdeck_connections` | gauge | Open connections |
  | `specdeck_turn_credentials_total` | counter | TURN credentials handed out |
  | `specdeck_refused_total` | counter | Refusals, labels `kind` (`peer`/`room`) and `reason` (the `Refusal` enum) |
  | `specdeck_build_info` | gauge (1) | Label `version` |

- Counters are incremented at the same points that already call the `log::` functions
  (`room_opened`, `room_reclaimed`, `peer_joined`, refusals, TURN issuance), plus where a
  connection becomes a host and where a host connection ends; gauges are read from the
  service state at scrape time. Builder's call how to structure this (a `metrics` module next to
  `log.rs`, atomics or under the existing lock), and whether to hand-write the text format or use
  the `prometheus-client` crate; hand-writing is fine for this few metrics.
- Tests in `crates/server/tests/`: counts move as rooms open/close and viewers join; `/metrics` is
  404 on the main listener; the privacy test that checks the log for markers also checks
  `/metrics` output.

### Spec and docs (this repo)

- Record the change as an OpenSpec change (the repo's convention): a `sharing-service-metrics`
  requirement set, plus an update to `sharing-service-logging`'s "Logging documented for security
  reviewers" so the security docs say what the metrics hold and never hold.
- `docs/site/.../self-host/configuration.md`: document `SPECDECK_METRICS_LISTEN` and the metrics.
- `deploy/compose/compose.yaml`: commented-out `SPECDECK_METRICS_LISTEN`, with a note that Caddy
  only proxies 8080, so 9464 stays on the compose network unless published.
- `deploy/k8s/base/server.yaml`: the env var, a named `metrics` container port, and the port on the
  Service (or a separate one) so a cluster's Prometheus can scrape it; documented in
  `deploy/k8s/README.md` / `self-host/kubernetes.md`.
- Ships in the next release; `hz-cloud-01` follows the floating `:1` tag.

### Host (nixos-config, `hosts/hz-cloud-01/specdeck.nix`)

- Set `SPECDECK_METRICS_LISTEN=0.0.0.0:9464` in the container and publish it on loopback only
  (`127.0.0.1:19464:9464`; 9464 on the host is the forwarder's), like 8080. Not on `0.0.0.0`: podman's published ports are DNAT rules
  that bypass the NixOS INPUT firewall. Not on the tailnet IP directly: podman would then need
  tailscaled up before the container starts, so a Tailscale failure would take down the public
  service.
- Make it reachable on the tailnet only with a small forwarder bound to `tailscale0` (e.g.
  `tailscale serve --tcp 9464 tcp://127.0.0.1:9464` as a oneshot, or a socket-activated proxy),
  and `networking.firewall.interfaces.tailscale0.allowedTCPPorts = [9464]` if the forwarder needs
  it. Builder's call which forwarder; the rule is: public service never depends on Tailscale, and
  9464 is never reachable off the tailnet. Verify from the internet that 9464 is closed.
- The tailnet policy, kept in the Tailscale admin console (not in any repo), must let the Alloy
  host reach `hz-cloud-01:9464`, as it already allows :9100. Nick changes it by hand; the plan
  gives the exact rule to add.
- Deploy only after the release with metrics is out.

### Monitoring (Dealdodo/scraper, `infra/observability/`)

The observability stack is being moved from `homelab-um773-01` to `homelab-n100-04` right now (the
homelab environments plan thread). After the move, a small Alloy stays on `homelab-um773-01` for
its local apps and the main stack (Grafana, Mimir) runs on `homelab-n100-04`. This PR is made
**after that move lands**, against the new layout, so it does not conflict with it.

- The Alloy config that scrapes the tailnet hosts' node_exporters (today `config.alloy.prod`'s
  `prometheus.scrape "node"`; on `homelab-n100-04` after the move): a `prometheus.scrape
  "specdeck"` with target `100.108.106.96:9464`,
  `job = "specdeck"`, `instance = "hz-cloud-01"`, forwarded to Mimir.
- `dashboards/specdeck.json`, provisioned like `hosts.json`. Panels:
  - Sessions started: today, last 7 days, last 30 days (`increase(specdeck_sessions_started_total[...])`)
  - Sessions started per day (bar chart)
  - People sharing now / watching now (stat), and over time (time series)
  - Daily peak of people sharing and watching (`max_over_time`)
  - Viewer joins per day (labelled "reconnects included")
  - Median/p90 session length (from `specdeck_session_duration_seconds`)
  - Refusals by reason; TURN credentials per day
  - Up/version (`up{job="specdeck"}`, `specdeck_build_info`)
- It moves with the stack when observability moves to `homelab-n100-04`.

## Order of work

1. specdeck PR: server metrics, tests, OpenSpec change, docs, compose/k8s. Release.
2. nixos-config PR: expose 9464 on the tailnet on `hz-cloud-01`. Deploy.
3. scraper PR, after the observability move to `homelab-n100-04` lands: Alloy scrape +
   dashboard. doco-cd picks it up.

## Calls made (not asked)

- Security docs say the hosted service keeps aggregate counts, without addresses or ids, on a
  separate monitoring system for 30 days.
- The metrics listener is off by default in both `deploy/compose` and `deploy/k8s`.

## Left to the builder

- Internal structure of the metrics code and the text-format choice (above).
- Histogram buckets for session length (suggest 1m, 5m, 15m, 30m, 1h, 2h, 4h, 8h).
- Dashboard layout and styling beyond the panel list.
