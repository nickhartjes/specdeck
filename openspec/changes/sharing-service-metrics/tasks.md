# Tasks

## 1. Server

- [x] 1.1 Count sessions, session length, rooms opened, viewer joins, TURN credentials and refusals in the service's state, and render them with the live gauges as `Service::metrics()`; verify with `cargo test -p specdeck-server --test metrics`
- [x] 1.2 Serve them at `/metrics` on `SPECDECK_METRICS_LISTEN` only (`metrics_router`), never on the main router; verify the 404 on the main router with and without the web viewer, and that the metrics hold none of the privacy markers

## 2. Docs and deployments

- [x] 2.1 Document `SPECDECK_METRICS_LISTEN` and every metric in `self-host/configuration.md`, and what the metrics hold in `security/sharing-service.md`
- [x] 2.2 Add the setting, commented out, to the Compose file and the Kubernetes manifest, with how to keep it off the public network
