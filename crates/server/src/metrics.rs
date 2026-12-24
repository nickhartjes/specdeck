//! The service's usage metrics (the `sharing-service-metrics` spec), in the Prometheus text
//! format. As in [`crate::log`], everything recorded here is a number or one of the enums below,
//! never text, so room ids, codes, claims, connection ids and addresses cannot reach the metrics.
//! The counters live in the service's state, under its lock; the gauges are read from that state
//! when the metrics are asked for.

use std::collections::HashMap;
use std::fmt::Write;
use std::time::Duration;

use crate::log::Refusal;

/// Upper bounds of the session length histogram's buckets, in seconds; `+Inf` follows.
const SESSION_BUCKETS: [u64; 8] = [60, 300, 900, 1800, 3600, 7200, 14400, 28800];

/// What was refused: a join or connection, or a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RefusedKind {
    Peer,
    Room,
}

impl RefusedKind {
    fn label(self) -> &'static str {
        match self {
            RefusedKind::Peer => "peer",
            RefusedKind::Room => "room",
        }
    }
}

#[derive(Default)]
pub(crate) struct Metrics {
    sessions_started: u64,
    rooms_opened: u64,
    viewer_joins: u64,
    turn_credentials: u64,
    refused: HashMap<(RefusedKind, Refusal), u64>,
    /// Sessions that ended within each of [`SESSION_BUCKETS`], not cumulative.
    session_buckets: [u64; SESSION_BUCKETS.len()],
    sessions_ended: u64,
    session_seconds: f64,
}

/// The numbers read from the service's state when the metrics are asked for.
pub(crate) struct Gauges {
    pub(crate) rooms: usize,
    pub(crate) hosts: usize,
    pub(crate) viewers: usize,
    pub(crate) connections: usize,
}

impl Metrics {
    pub(crate) fn session_started(&mut self) {
        self.sessions_started += 1;
    }

    pub(crate) fn session_ended(&mut self, lasted: Duration) {
        let seconds = lasted.as_secs_f64();
        if let Some(i) = SESSION_BUCKETS.iter().position(|&le| seconds <= le as f64) {
            self.session_buckets[i] += 1;
        }
        self.sessions_ended += 1;
        self.session_seconds += seconds;
    }

    pub(crate) fn room_opened(&mut self) {
        self.rooms_opened += 1;
    }

    pub(crate) fn viewer_joined(&mut self) {
        self.viewer_joins += 1;
    }

    pub(crate) fn turn_issued(&mut self) {
        self.turn_credentials += 1;
    }

    pub(crate) fn refused(&mut self, kind: RefusedKind, reason: Refusal) {
        *self.refused.entry((kind, reason)).or_default() += 1;
    }
}

fn header(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} {kind}");
}

fn single(out: &mut String, name: &str, kind: &str, help: &str, value: impl std::fmt::Display) {
    header(out, name, kind, help);
    let _ = writeln!(out, "{name} {value}");
}

/// The metrics in the Prometheus text exposition format, version 0.0.4.
pub(crate) fn render(metrics: &Metrics, gauges: Gauges) -> String {
    let mut out = String::new();
    single(
        &mut out,
        "specdeck_sessions_started_total",
        "counter",
        "Sharing sessions started: host connections whose first room was opened fresh.",
        metrics.sessions_started,
    );

    let name = "specdeck_session_duration_seconds";
    header(
        &mut out,
        name,
        "histogram",
        "How long sharing sessions lasted, in seconds; one sample per session.",
    );
    let mut cumulative = 0;
    for (le, count) in SESSION_BUCKETS.iter().zip(metrics.session_buckets) {
        cumulative += count;
        let _ = writeln!(out, "{name}_bucket{{le=\"{le}\"}} {cumulative}");
    }
    let _ = writeln!(out, "{name}_bucket{{le=\"+Inf\"}} {}", metrics.sessions_ended);
    let _ = writeln!(out, "{name}_sum {}", metrics.session_seconds);
    let _ = writeln!(out, "{name}_count {}", metrics.sessions_ended);

    single(
        &mut out,
        "specdeck_rooms_opened_total",
        "counter",
        "Rooms opened; one session opens several as it replaces its code.",
        metrics.rooms_opened,
    );
    single(
        &mut out,
        "specdeck_viewer_joins_total",
        "counter",
        "Viewer joins, reconnects included.",
        metrics.viewer_joins,
    );
    single(
        &mut out,
        "specdeck_turn_credentials_total",
        "counter",
        "TURN credentials handed out.",
        metrics.turn_credentials,
    );

    let name = "specdeck_refused_total";
    header(&mut out, name, "counter", "Joins, connections and rooms refused, by reason.");
    // Every pair from the start, at 0: Prometheus' increase() misses a series' first sample.
    for kind in [RefusedKind::Peer, RefusedKind::Room] {
        for reason in Refusal::ALL {
            let count = metrics.refused.get(&(kind, reason)).copied().unwrap_or(0);
            let kind = kind.label();
            let _ = writeln!(out, "{name}{{kind=\"{kind}\",reason=\"{reason}\"}} {count}");
        }
    }

    single(
        &mut out,
        "specdeck_rooms",
        "gauge",
        "Rooms open, or kept for a host that is away.",
        gauges.rooms,
    );
    single(
        &mut out,
        "specdeck_hosts",
        "gauge",
        "Connections hosting a room: people sharing.",
        gauges.hosts,
    );
    single(
        &mut out,
        "specdeck_viewers",
        "gauge",
        "Viewers connected: people watching.",
        gauges.viewers,
    );
    single(&mut out, "specdeck_connections", "gauge", "Open connections.", gauges.connections);

    header(&mut out, "specdeck_build_info", "gauge", "The service's version.");
    let _ = writeln!(out, "specdeck_build_info{{version=\"{}\"}} 1", env!("CARGO_PKG_VERSION"));
    out
}
