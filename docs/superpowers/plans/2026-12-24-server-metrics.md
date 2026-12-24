# Sharing service usage metrics: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Expose usage metrics from the SpecDeck sharing service on a separate, tailnet-only `/metrics` port, and show them on a Grafana dashboard.

**Architecture:** A `metrics` module in `crates/server` keeps counters inside the service's existing `Inner` state (under its lock) and renders the Prometheus text format with gauges read at scrape time. `main.rs` serves it on a second listener set by `SPECDECK_METRICS_LISTEN`. nixos-config exposes it on `hz-cloud-01`'s tailnet only. The Alloy collector in Dealdodo/scraper scrapes it into Mimir and a provisioned dashboard shows it.

**Tech Stack:** Rust (axum 0.8, tokio), hand-written Prometheus text format (no new crate), NixOS (podman oci-containers), Grafana Alloy, Grafana dashboard JSON.

**Spec:** `docs/superpowers/specs/2026-12-24-server-metrics-design.md`

## Global Constraints

- No metric label or value may carry a room id, invite code, connection id, claim, IP address or error text. Labels only take fixed enum values (`Refusal`, refused kind).
- `/metrics` is never served on the main listener (`SPECDECK_LISTEN`).
- `SPECDECK_METRICS_LISTEN` unset = no metrics listener at all (default in compose and k8s).
- A **session** is a host connection whose first room was opened fresh (not taken over with its claim). Code rotation on the same connection, and a host that reclaims its room, are not new sessions.
- Viewer joins count reconnects; their help text says so.
- Mimir keeps 30 days; the security docs say aggregate counts are kept on separate monitoring for 30 days, without addresses or ids.
- The public service on `hz-cloud-01` must not depend on Tailscale being up; 9464 is never reachable off the tailnet.
- Metric names, exactly: `specdeck_sessions_started_total`, `specdeck_session_duration_seconds`, `specdeck_rooms_opened_total`, `specdeck_viewer_joins_total`, `specdeck_turn_credentials_total`, `specdeck_refused_total{kind,reason}`, `specdeck_rooms`, `specdeck_hosts`, `specdeck_viewers`, `specdeck_connections`, `specdeck_build_info{version}`.
- Session duration buckets (seconds): 60, 300, 900, 1800, 3600, 7200, 14400, 28800, +Inf.

## Review Focus

1. A host whose connection drops and that reclaims its room within the hold: one session, not two (test in Task 1).
2. A host that rotates its code (opens a 2nd and 3rd room on the same connection): still one session (Task 1).
3. A build with the `web-viewer` feature: `/metrics` on the main listener is still 404 (Task 2).
4. Room ids, claims and addresses never show up in `/metrics` output, under the same markers the logging privacy test uses (Task 2).
5. `SPECDECK_METRICS_LISTEN` set to an address that cannot be bound: the process exits with an error at startup, it does not run silently without metrics (Task 2).

---

## PR 1: specdeck (`/home/nh/projects/github.com/nickhartjes/specdeck-metrics`, branch `feat/server-metrics`)

### Task 1: Count usage in the service

**Files:**
- Create: `crates/server/src/metrics.rs`
- Modify: `crates/server/src/lib.rs` (`Inner`, `Room`, `Role::Host`, `open_room`, `disconnect`, `admit`, `give_turn`, `handle`'s refusal branch, `Inner::reserve`'s busy refusal, `move_away_from`)
- Test: `crates/server/tests/metrics.rs`

**Interfaces:**
- Produces: `pub fn Service::metrics(&self) -> String` (Prometheus text exposition, version 0.0.4).
- Produces (crate-internal): `pub(crate) struct Metrics` with `fn session_started(&mut self)`, `fn session_ended(&mut self, lasted: Duration)`, `fn room_opened(&mut self)`, `fn viewer_joined(&mut self)`, `fn turn_issued(&mut self)`, `fn refused(&mut self, kind: RefusedKind, reason: Refusal)`; `pub(crate) enum RefusedKind { Peer, Room }`; `pub(crate) fn render(metrics: &Metrics, gauges: Gauges) -> String`; `pub(crate) struct Gauges { rooms: usize, hosts: usize, viewers: usize, connections: usize }`.

Session tracking: `Role::Host` gets `session: Instant`. When a `Role::New` connection becomes a host by opening a fresh room, call `session_started()` and set `session = now`. When it becomes a host by taking over a room, do not count; set `session` to that room's `session` (add `session: Instant` to `Room`, set when the room is opened, and carried onto rooms a host opens later from its `Role::Host.session`). When a host connection is removed in `disconnect`, call `session_ended(now - session)`. Refusals: increment wherever `Burst::PeerRefused`/`Burst::RoomRefused` is recorded (every occurrence, not throttled). Gauges: `hosts` = connections with `Role::Host` and non-empty `rooms`; `viewers` = `Role::Viewer` connections; `rooms` = `rooms.len()`; `connections` = `connection_total`.

- [ ] **Step 1: Write the failing tests** in `crates/server/tests/metrics.rs`, reusing the WebSocket `Client` pattern from `tests/logging.rs` (copy the helper; tests do not share modules). A helper `fn value(text: &str, series: &str) -> f64` finds the line starting with `series ` and parses its value.
  - `fresh_host_is_one_session`: host opens room A; `specdeck_sessions_started_total` == 1, `specdeck_rooms_opened_total` == 1, `specdeck_hosts` == 1, `specdeck_rooms` == 1.
  - `code_rotation_is_the_same_session`: same connection opens rooms A, B, C; sessions == 1, rooms_opened == 3, hosts == 1.
  - `reclaim_is_the_same_session`: host opens A with a claim, disconnects, new connection opens A with the same claim; sessions == 1, `specdeck_session_duration_seconds_count` == 1 after the first disconnect.
  - `viewer_joins_and_gauges`: host opens A, two viewers join; `specdeck_viewer_joins_total` == 2, `specdeck_viewers` == 2; one viewer leaves; viewers == 1, joins still 2.
  - `unknown_room_is_counted`: viewer joins a room that does not exist; `specdeck_refused_total{kind="peer",reason="unknown_room"}` == 1.
  - `turn_credentials_counted`: with a `TurnConfig`, a host asks for credentials; `specdeck_turn_credentials_total` == 1.
  - `format_is_prometheus`: output has `# HELP` and `# TYPE` for every metric in Global Constraints, `specdeck_build_info{version="<CARGO_PKG_VERSION>"} 1`, histogram `_bucket{le="60"}` … `le="+Inf"`, `_sum`, `_count`, and ends with `\n`.
- [ ] **Step 2: Run** `cargo test -p specdeck-server --test metrics` — expect compile failure (`no method named metrics`).
- [ ] **Step 3: Implement** `metrics.rs` and the hooks in `lib.rs` as described above. `Metrics` lives in `Inner` as `metrics: Metrics`. `Service::metrics` takes the lock once, builds `Gauges`, and calls `render`. Help text for `specdeck_viewer_joins_total`: `Viewer joins, reconnects included.` Help text for `specdeck_sessions_started_total`: `Sharing sessions started: host connections whose first room was opened fresh.`
- [ ] **Step 4: Run** `cargo test -p specdeck-server` — all pass, including existing `logging`, `rooms`, `stop`, `web`.
- [ ] **Step 5: Commit** `feat(server): count sessions, viewers and refusals for metrics`.

### Task 2: Serve `/metrics` on its own listener

**Files:**
- Modify: `crates/server/src/lib.rs` (add `metrics_router`), `crates/server/src/main.rs` (doc comment list, `SPECDECK_METRICS_LISTEN`)
- Test: `crates/server/tests/metrics.rs`, `crates/server/tests/web.rs`

**Interfaces:**
- Consumes: `Service::metrics(&self) -> String`.
- Produces: `pub fn metrics_router(service: Arc<Service>) -> Router` — only `GET /metrics`, `content-type: text/plain; version=0.0.4; charset=utf-8`.

- [ ] **Step 1: Write the failing tests:**
  - `metrics.rs::metrics_router_serves_text`: `metrics_router(service).oneshot(GET /metrics)` → 200, the content type above, body contains `specdeck_sessions_started_total`.
  - `metrics.rs::main_router_has_no_metrics`: `router(service).oneshot(GET /metrics)` → 404.
  - `web.rs::web_viewer_router_has_no_metrics` (behind the same feature gate the file uses): with a `WebViewer`, `GET /metrics` → 404, not the viewer page.
  - `metrics.rs::metrics_hold_no_identifiers`: host opens a room whose id and claim contain the marker strings the logging privacy test uses, a viewer joins and a wrong code is tried; the `/metrics` body contains none of the markers, no `.` dotted IPv4 address, and no `:` in any label value.
- [ ] **Step 2: Run** `cargo test -p specdeck-server` — new tests fail (`metrics_router` not found).
- [ ] **Step 3: Implement** `metrics_router` in `lib.rs`. In `main.rs`, read `SPECDECK_METRICS_LISTEN`; if set, bind a `TcpListener` **before** `log::started` (a bind failure returns the error from `main`, so the process exits non-zero), and spawn `axum::serve(listener, metrics_router(service.clone()))` with graceful shutdown on the same stop signal. Add it to the doc-comment list: `` `SPECDECK_METRICS_LISTEN`: address for Prometheus metrics at `/metrics` (default: none, no metrics); keep it off the public network ``.
- [ ] **Step 4: Run** `cargo test -p specdeck-server --all-features` and `cargo test -p specdeck-server`; then by hand: `SPECDECK_METRICS_LISTEN=127.0.0.1:9464 cargo run -p specdeck-server &`, `curl -s 127.0.0.1:9464/metrics | head`, `curl -s -o /dev/null -w '%{http_code}' 127.0.0.1:8080/metrics` → `404`; `SPECDECK_METRICS_LISTEN=256.0.0.1:1 cargo run -p specdeck-server` exits non-zero.
- [ ] **Step 5: Commit** `feat(server): serve metrics on SPECDECK_METRICS_LISTEN`.

### Task 3: Spec, docs and deployments

**Files:**
- Create: `openspec/changes/sharing-service-metrics/{.openspec.yaml,proposal.md,design.md,tasks.md,specs/sharing-service-metrics/spec.md,specs/sharing-service-logging/spec.md}` (follow the layout of an archived change such as `openspec/changes/archive/2026-11-06-publish-signalling-image/`; use the repo's `openspec-propose` skill conventions)
- Modify: `docs/site/src/content/docs/self-host/configuration.md`, `docs/site/src/content/docs/self-host/docker-compose.md`, `docs/site/src/content/docs/self-host/kubernetes.md`, the security doc that has "keeps rooms and connections in memory only" (find with `git grep -n "in memory only"`), `deploy/compose/compose.yaml`, `deploy/k8s/base/server.yaml`, `deploy/k8s/README.md`

- [ ] **Step 1:** Write the OpenSpec change. `sharing-service-metrics` requirements: off unless `SPECDECK_METRICS_LISTEN` is set; never on the main listener; the metric list and the session definition from Global Constraints; no identifiers (with a scenario mirroring the logging privacy scenario). Modify `sharing-service-logging`'s "Logging documented for security reviewers" to also cover metrics. Run `openspec validate sharing-service-metrics --strict` if the CLI is available (`npx -y @fission-ai/openspec validate …` otherwise); expect valid.
- [ ] **Step 2:** Docs: `configuration.md` gets `SPECDECK_METRICS_LISTEN` and a table of the metrics with one-line meanings; the security doc gets: the service can expose aggregate counts (sessions, viewers, refusals) without room ids, codes, addresses or set-up messages; the hosted service keeps them on a separate monitoring system for 30 days.
- [ ] **Step 3:** `deploy/compose/compose.yaml`: a commented `# SPECDECK_METRICS_LISTEN: 0.0.0.0:9464` with a comment that Caddy only proxies 8080, so 9464 stays on the compose network unless you publish it. `deploy/k8s/base/server.yaml`: commented env entry plus a named `metrics` container port 9464 and a commented Service port, so turning it on is uncommenting; README/kubernetes.md say how and warn not to expose it through the Ingress.
- [ ] **Step 4: Verify:** `just check` (fmt, clippy `-D warnings`, workspace tests, pnpm lint/typecheck/test, node tests) passes; `kubectl kustomize deploy/k8s/base >/dev/null` succeeds if kubectl is available; `docker compose -f deploy/compose/compose.yaml config -q` with dummy env succeeds if docker is available.
- [ ] **Step 5: Commit** `docs: sharing service metrics spec, self-host docs and deployments`, push, open the PR. Fable review of the whole branch before handing back.

**Release (gated: Nick merges/approves):** after merge, cut the next minor release with the repo's release flow (`.github/workflows/release.yml`). `hz-cloud-01` follows `:1`.

---

## PR 2: nixos-config (`hosts/hz-cloud-01/specdeck.nix`)

### Task 4: Expose metrics on the tailnet only

**Files:** Modify `hosts/hz-cloud-01/specdeck.nix` (and `configuration.nix` only if the firewall entry lives there).

- [ ] **Step 1:** Container: env `SPECDECK_METRICS_LISTEN = "0.0.0.0:9464"`, port `"127.0.0.1:9464:9464"`.
- [ ] **Step 2:** Tailnet forwarder that does not gate the container: a systemd service `specdeck-metrics-tailnet` (`after`/`wants` `tailscaled.service` and `podman-specdeck-server.service`, `Restart=always`) running `socat TCP-LISTEN:9464,bind=<tailnet IP from tailscale ip -4 at start>,fork,reuseaddr TCP:127.0.0.1:9464`, or `tailscale serve --tcp=9464 tcp://127.0.0.1:9464` if the host's tailscale supports it non-interactively (implementer's call; prefer `tailscale serve` if it works with `--bg`). `podman-specdeck-server.service` must not depend on it. `networking.firewall.interfaces.tailscale0.allowedTCPPorts = [9464]` for the socat variant.
- [ ] **Step 3: Verify:** `nix build .#nixosConfigurations.hz-cloud-01.config.system.build.toplevel` (or the repo's `just` equivalent) succeeds. After deploy (gated, after the release): from a tailnet host `curl -s 100.108.106.96:9464/metrics | head` works; from outside the tailnet `nc -zvw3 <public IP> 9464` fails; `https://specdeck.hartj.es/metrics` is 404.
- [ ] **Step 4: Commit + PR** `feat(hz-cloud-01): expose SpecDeck metrics on the tailnet`. Fable review.

**Manual (Nick, Tailscale admin console):** allow the Alloy host (the observability host, `homelab-n100-04` after the move) to reach `hz-cloud-01` on `tcp:9464`, next to the existing `:9100` rule.

---

## PR 3: Dealdodo/scraper (`infra/observability/`), after the observability move lands

### Task 5: Scrape and dashboard

**Files:** Modify the Alloy config that holds `prometheus.scrape "node"` after the move; create `infra/observability/dashboards/specdeck.json`; register it in the Grafana dashboard provisioning if that file lists dashboards explicitly.

- [ ] **Step 1:** Add `prometheus.scrape "specdeck"`: target `{ "__address__" = "100.108.106.96:9464", job = "specdeck", instance = "hz-cloud-01" }`, `scrape_interval = "30s"`, forward to the same Mimir `remote_write` receiver as `"node"`.
- [ ] **Step 2:** Dashboard `specdeck.json` (uid `specdeck`, title `SpecDeck sharing service`, Mimir datasource as in `hosts.json`, timezone `Europe/Amsterdam`), panels:
  - Stats: sessions today `increase(specdeck_sessions_started_total[$__range])` with a "today so far" time range override, last 7d, last 30d; people sharing now `specdeck_hosts`; watching now `specdeck_viewers`; up `up{job="specdeck"}`; version `specdeck_build_info`.
  - Bars: sessions per day `increase(specdeck_sessions_started_total[1d])` at 1d interval; viewer joins per day (title says "reconnects included").
  - Time series: `specdeck_hosts`, `specdeck_viewers`; daily peak `max_over_time(specdeck_hosts[1d])`, `max_over_time(specdeck_viewers[1d])`.
  - Session length p50/p90: `histogram_quantile(0.5|0.9, sum by (le) (rate(specdeck_session_duration_seconds_bucket[1d])))`.
  - Refusals by reason `sum by (kind, reason) (increase(specdeck_refused_total[1h]))`; TURN credentials per day.
- [ ] **Step 3: Verify:** `alloy fmt` on the changed config (via `nix run nixpkgs#grafana-alloy -- fmt <file>`) is clean; `jq . specdeck.json` parses; after doco-cd deploys (gated on PR 1 release + PR 2 deploy + the policy rule), `up{job="specdeck"} == 1` in Grafana Explore and the dashboard shows data.
- [ ] **Step 4: Commit + PR** `feat(observability): SpecDeck sharing service dashboard`. Fable review.
