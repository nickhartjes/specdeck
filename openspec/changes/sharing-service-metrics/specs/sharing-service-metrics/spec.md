# Spec Delta

## Purpose

Lets the people who run a sharing service see how much it is used (sessions, people sharing and watching, refusals) from a monitoring system, without the metrics revealing which session anyone joined or how to join one.

## ADDED Requirements

### Requirement: Metrics on their own address
The sharing service SHALL serve usage metrics in the Prometheus text exposition format (version 0.0.4) at `/metrics` on the address set by `SPECDECK_METRICS_LISTEN`, and only there. Without that setting it SHALL serve no metrics. Its main address SHALL NOT serve `/metrics`, with or without the web viewer. An address that cannot be bound SHALL stop the service at start with an error.

#### Scenario: Metrics turned on
- **WHEN** the service runs with `SPECDECK_METRICS_LISTEN=127.0.0.1:9464`
- **THEN** `GET http://127.0.0.1:9464/metrics` answers with the metrics as `text/plain; version=0.0.4`, and `GET /metrics` on the main address answers 404

#### Scenario: Metrics off
- **WHEN** the service runs without `SPECDECK_METRICS_LISTEN`
- **THEN** it listens only on its main address, which answers 404 for `/metrics`

### Requirement: What is counted
The service SHALL expose `specdeck_sessions_started_total`, `specdeck_session_duration_seconds` (a histogram, buckets from 60 to 28800 seconds), `specdeck_rooms_opened_total`, `specdeck_viewer_joins_total`, `specdeck_turn_credentials_total`, `specdeck_refused_total` with labels `kind` and `reason`, the gauges `specdeck_rooms`, `specdeck_hosts`, `specdeck_viewers` and `specdeck_connections`, and `specdeck_build_info` with label `version`.

#### Scenario: Viewers join and leave
- **WHEN** a host opens a room, two viewers join and one leaves
- **THEN** viewer joins is 2, viewers is 1 and hosts is 1

### Requirement: Sessions are host connections
A session SHALL start when a connection opens its first room fresh. Opening further rooms on the same connection, or taking a room over with its claim, SHALL NOT start another. Viewer joins SHALL count every join, reconnects included.

#### Scenario: A host replaces its code
- **WHEN** a host opens a room, then two more on the same connection
- **THEN** sessions started is 1, rooms opened is 3 and hosts is 1

#### Scenario: A host takes its room back
- **WHEN** a host that opened a room with a claim disconnects and a new connection opens the room with the same claim
- **THEN** sessions started stays 1, and once the new connection ends and the room's hold is over, session length has exactly one sample

### Requirement: Nothing to join with, no addresses
The metrics SHALL NOT contain room ids, invite codes, claims or their hashes, connection ids, set-up messages, TURN credentials, error text or client IP addresses. Label values SHALL be fixed words.

#### Scenario: Markers never reach the metrics
- **WHEN** a host opens a room whose id and claim contain a known marker, a viewer joins and sends a set-up message with a marker, gets TURN credentials, and a wrong code is tried
- **THEN** the metrics contain no marker, connection id, TURN credential, client address or relay host
