//! The sharing service's usage metrics (`sharing-service-metrics`), read from `Service::metrics`
//! while WebSocket test clients use the service.

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use futures_util::{SinkExt, StreamExt};
use specdeck_protocol::signal_auth::{DescriptionKind, SignedDescription};
use specdeck_protocol::signalling::{ClientMessage, ServerMessage, SignalPayload};
use specdeck_server::{Config, Service, TurnConfig, metrics_router, router, serve};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tower::ServiceExt;

const CLAIM: &str = "claim-0123456789abcdef0123456789abcdef";

struct Client(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Client {
    async fn connect(url: &str) -> Self {
        Self(tokio_tungstenite::connect_async(url).await.unwrap().0)
    }

    async fn send(&mut self, message: ClientMessage) {
        let text = serde_json::to_string(&message).unwrap();
        self.0.send(Message::Text(text.into())).await.unwrap();
    }

    async fn recv(&mut self) -> ServerMessage {
        let message = tokio::time::timeout(Duration::from_secs(5), self.0.next())
            .await
            .expect("no message")
            .unwrap()
            .unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    async fn close(mut self) {
        self.0.close(None).await.unwrap();
    }
}

async fn start_with(config: Config) -> (String, Arc<Service>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/signal", listener.local_addr().unwrap());
    let service = Arc::new(Service::new(config));
    tokio::spawn(serve(listener, service.clone()));
    (url, service)
}

async fn start() -> (String, Arc<Service>) {
    start_with(Config::default()).await
}

fn host_with(room: &str, claim: Option<&str>) -> ClientMessage {
    ClientMessage::Host { room: room.into(), claim: claim.map(Into::into) }
}

async fn open_on(host: &mut Client, room: &str, claim: Option<&str>) {
    host.send(host_with(room, claim)).await;
    assert!(matches!(host.recv().await, ServerMessage::RoomOpened { .. }));
}

async fn open(url: &str, room: &str, claim: Option<&str>) -> Client {
    let mut host = Client::connect(url).await;
    open_on(&mut host, room, claim).await;
    host
}

async fn join(url: &str, room: &str, host: &mut Client) -> Client {
    let mut viewer = Client::connect(url).await;
    viewer.send(ClientMessage::Join { room: room.into() }).await;
    assert!(matches!(viewer.recv().await, ServerMessage::Joined { .. }));
    assert!(matches!(host.recv().await, ServerMessage::ViewerJoined { .. }));
    viewer
}

/// The value of the sample `series` (name and labels, exactly as written), if there is one.
fn value(text: &str, series: &str) -> Option<f64> {
    text.lines()
        .find_map(|line| line.strip_prefix(series)?.strip_prefix(' '))
        .map(|v| v.trim().parse().unwrap())
}

fn get(service: &Service, series: &str) -> f64 {
    let text = service.metrics();
    value(&text, series).unwrap_or_else(|| panic!("no {series} in:\n{text}"))
}

/// Waits until `series` has `expected`: the service handles disconnects on its own tasks.
async fn until(service: &Service, series: &str, expected: f64) {
    for _ in 0..250 {
        if value(&service.metrics(), series) == Some(expected) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{series} never became {expected} in:\n{}", service.metrics());
}

#[tokio::test]
async fn fresh_host_is_one_session() {
    let (url, service) = start().await;
    let _host = open(&url, "room-a", None).await;
    assert_eq!(get(&service, "specdeck_sessions_started_total"), 1.0);
    assert_eq!(get(&service, "specdeck_rooms_opened_total"), 1.0);
    assert_eq!(get(&service, "specdeck_hosts"), 1.0);
    assert_eq!(get(&service, "specdeck_rooms"), 1.0);
    assert_eq!(get(&service, "specdeck_connections"), 1.0);
}

#[tokio::test]
async fn code_rotation_is_the_same_session() {
    let (url, service) = start().await;
    let mut host = open(&url, "room-a", None).await;
    open_on(&mut host, "room-b", None).await;
    open_on(&mut host, "room-c", None).await;
    assert_eq!(get(&service, "specdeck_sessions_started_total"), 1.0);
    assert_eq!(get(&service, "specdeck_rooms_opened_total"), 3.0);
    assert_eq!(get(&service, "specdeck_hosts"), 1.0);
}

fn short_hold() -> Config {
    Config { room_hold: Duration::from_millis(300), ..Config::default() }
}

#[tokio::test]
async fn reclaim_is_the_same_session() {
    let (url, service) = start().await;
    open(&url, "room-a", Some(CLAIM)).await.close().await;
    until(&service, "specdeck_hosts", 0.0).await;
    // Kept for the host: the session has not ended.
    assert_eq!(get(&service, "specdeck_session_duration_seconds_count"), 0.0);
    let _back = open(&url, "room-a", Some(CLAIM)).await;
    assert_eq!(get(&service, "specdeck_sessions_started_total"), 1.0);
    assert_eq!(get(&service, "specdeck_rooms_opened_total"), 1.0);
    assert_eq!(get(&service, "specdeck_hosts"), 1.0);
}

#[tokio::test]
async fn a_host_that_takes_a_room_from_an_open_connection_is_the_same_session() {
    let (url, service) = start().await;
    let _old = open(&url, "room-a", Some(CLAIM)).await;
    let _new = open(&url, "room-a", Some(CLAIM)).await;
    assert_eq!(get(&service, "specdeck_sessions_started_total"), 1.0);
}

#[tokio::test]
async fn two_hosts_are_two_sessions() {
    let (url, service) = start().await;
    let _a = open(&url, "room-a", None).await;
    let _b = open(&url, "room-b", None).await;
    assert_eq!(get(&service, "specdeck_sessions_started_total"), 2.0);
    assert_eq!(get(&service, "specdeck_hosts"), 2.0);
}

#[tokio::test]
async fn viewer_joins_and_gauges() {
    let (url, service) = start().await;
    let mut host = open(&url, "room-a", None).await;
    let first = join(&url, "room-a", &mut host).await;
    let _second = join(&url, "room-a", &mut host).await;
    assert_eq!(get(&service, "specdeck_viewer_joins_total"), 2.0);
    assert_eq!(get(&service, "specdeck_viewers"), 2.0);
    assert_eq!(get(&service, "specdeck_connections"), 3.0);
    first.close().await;
    until(&service, "specdeck_viewers", 1.0).await;
    assert_eq!(get(&service, "specdeck_viewer_joins_total"), 2.0);
    // Viewers are not hosts.
    assert_eq!(get(&service, "specdeck_hosts"), 1.0);
    assert_eq!(get(&service, "specdeck_sessions_started_total"), 1.0);
}

#[tokio::test]
async fn a_session_ends_when_its_host_leaves() {
    let (url, service) = start().await;
    open(&url, "room-a", None).await.close().await;
    until(&service, "specdeck_session_duration_seconds_count", 1.0).await;
    assert_eq!(get(&service, "specdeck_session_duration_seconds_bucket{le=\"60\"}"), 1.0);
    assert_eq!(get(&service, "specdeck_hosts"), 0.0);
    assert_eq!(get(&service, "specdeck_rooms"), 0.0);
}

#[tokio::test]
async fn unknown_room_is_counted() {
    let (url, service) = start().await;
    let mut viewer = Client::connect(&url).await;
    viewer.send(ClientMessage::Join { room: "nowhere".into() }).await;
    assert!(matches!(viewer.recv().await, ServerMessage::Error { .. }));
    assert_eq!(get(&service, "specdeck_refused_total{kind=\"peer\",reason=\"unknown_room\"}"), 1.0);
}

#[tokio::test]
async fn turn_credentials_counted() {
    let turn = TurnConfig {
        secret: "turn-secret".into(),
        urls: vec!["turn:turn.example.com:3478?transport=udp".into()],
        ttl: Duration::from_secs(600),
    };
    let (url, service) = start_with(Config { turn: Some(turn), ..Config::default() }).await;
    let mut host = open(&url, "room-a", None).await;
    host.send(ClientMessage::TurnCredentials).await;
    assert!(matches!(host.recv().await, ServerMessage::TurnCredentials { .. }));
    assert_eq!(get(&service, "specdeck_turn_credentials_total"), 1.0);
}

#[tokio::test]
async fn format_is_prometheus() {
    let service = Service::new(Config::default());
    let text = service.metrics();
    for (name, kind) in [
        ("specdeck_sessions_started_total", "counter"),
        ("specdeck_session_duration_seconds", "histogram"),
        ("specdeck_rooms_opened_total", "counter"),
        ("specdeck_viewer_joins_total", "counter"),
        ("specdeck_turn_credentials_total", "counter"),
        ("specdeck_refused_total", "counter"),
        ("specdeck_rooms", "gauge"),
        ("specdeck_hosts", "gauge"),
        ("specdeck_viewers", "gauge"),
        ("specdeck_connections", "gauge"),
        ("specdeck_build_info", "gauge"),
    ] {
        assert!(text.contains(&format!("# HELP {name} ")), "no HELP for {name}:\n{text}");
        assert!(text.contains(&format!("# TYPE {name} {kind}\n")), "no TYPE for {name}:\n{text}");
    }
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(value(&text, &format!("specdeck_build_info{{version=\"{version}\"}}")), Some(1.0));
    for le in ["60", "300", "900", "1800", "3600", "7200", "14400", "28800", "+Inf"] {
        let bucket = format!("specdeck_session_duration_seconds_bucket{{le=\"{le}\"}}");
        assert_eq!(value(&text, &bucket), Some(0.0), "{bucket}");
    }
    assert_eq!(value(&text, "specdeck_session_duration_seconds_sum"), Some(0.0));
    assert_eq!(value(&text, "specdeck_session_duration_seconds_count"), Some(0.0));
    assert!(text.contains("Viewer joins, reconnects included."));
    assert!(text.ends_with('\n'));
}

// The metrics listener.

#[tokio::test]
async fn metrics_router_serves_text() {
    let service = Arc::new(Service::new(Config::default()));
    let request = Request::get("/metrics").body(Body::empty()).unwrap();
    let response = metrics_router(service).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/plain; version=0.0.4; charset=utf-8"
    );
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert!(String::from_utf8(body.to_vec()).unwrap().contains("specdeck_sessions_started_total"));
}

#[tokio::test]
async fn main_router_has_no_metrics() {
    let service = Arc::new(Service::new(Config::default()));
    let request = Request::get("/metrics").body(Body::empty()).unwrap();
    let response = router(service).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn metrics_hold_no_identifiers() {
    let turn = TurnConfig {
        secret: "MARKER-SECRET".into(),
        urls: vec!["turn:turn.example.com:3478?transport=udp".into()],
        ttl: Duration::from_secs(600),
    };
    let (url, service) = start_with(Config { turn: Some(turn), ..Config::default() }).await;
    let room = "MARKER-ROOM-0123456789abcdef";
    let mut host = open(&url, room, Some("MARKER-CLAIM-0123456789abcdef0123456789")).await;
    let mut viewer = Client::connect(&url).await;
    viewer.send(ClientMessage::Join { room: room.into() }).await;
    let ServerMessage::Joined { connection } = viewer.recv().await else { panic!() };
    assert!(matches!(host.recv().await, ServerMessage::ViewerJoined { .. }));
    viewer
        .send(ClientMessage::Signal {
            connection: connection.clone(),
            payload: SignalPayload::Description(SignedDescription {
                kind: DescriptionKind::Offer,
                sdp: "v=0 MARKER-SDP".into(),
                mac: "MARKER-MAC".into(),
            }),
        })
        .await;
    assert!(matches!(host.recv().await, ServerMessage::Signal { .. }));
    viewer.send(ClientMessage::TurnCredentials).await;
    let ServerMessage::TurnCredentials { username, credential, .. } = viewer.recv().await else {
        panic!()
    };
    let mut wrong = Client::connect(&url).await;
    wrong.send(ClientMessage::Join { room: "MARKER-WRONG".into() }).await;
    assert!(matches!(wrong.recv().await, ServerMessage::Error { .. }));

    let text = service.metrics();
    assert!(text.contains("reason=\"unknown_room\""), "{text}");
    // Named, not printed: a failing test prints no secret by itself.
    for (name, secret) in [
        ("the marker", "MARKER"),
        ("the connection", connection.as_str()),
        ("the TURN username", username.as_str()),
        ("the TURN credential", credential.as_str()),
        ("the address", "127.0.0.1"),
        ("the relay's host", "turn.example.com"),
    ] {
        assert!(!text.contains(secret), "{name} in the metrics:\n{text}");
    }
    // Label values are fixed words: no addresses, no ids.
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        if let Some(labels) = line.split_once('{').map(|(_, rest)| rest) {
            assert!(!labels.contains(':'), "{line}");
        }
    }
}

#[tokio::test]
async fn a_reconnecting_host_is_one_session_length_sample() {
    let (url, service) = start_with(short_hold()).await;
    open(&url, "room-a", Some(CLAIM)).await.close().await;
    until(&service, "specdeck_hosts", 0.0).await;
    open(&url, "room-a", Some(CLAIM)).await.close().await;
    until(&service, "specdeck_rooms", 0.0).await;
    until(&service, "specdeck_session_duration_seconds_count", 1.0).await;
    assert_eq!(get(&service, "specdeck_sessions_started_total"), 1.0);
}

#[tokio::test]
async fn a_host_that_does_not_return_ends_its_session_when_the_hold_ends() {
    let (url, service) = start_with(short_hold()).await;
    open(&url, "room-a", Some(CLAIM)).await.close().await;
    until(&service, "specdeck_hosts", 0.0).await;
    assert_eq!(get(&service, "specdeck_session_duration_seconds_count"), 0.0);
    until(&service, "specdeck_session_duration_seconds_count", 1.0).await;
    // Measured until the host left, not until the hold ended.
    assert!(get(&service, "specdeck_session_duration_seconds_sum") < 0.3);
}

#[tokio::test]
async fn the_connection_a_room_was_taken_from_does_not_end_the_session() {
    let (url, service) = start_with(short_hold()).await;
    let old = open(&url, "room-a", Some(CLAIM)).await;
    let new = open(&url, "room-a", Some(CLAIM)).await;
    old.close().await;
    until(&service, "specdeck_connections", 1.0).await;
    assert_eq!(get(&service, "specdeck_session_duration_seconds_count"), 0.0);
    new.close().await;
    until(&service, "specdeck_session_duration_seconds_count", 1.0).await;
}

#[tokio::test]
async fn every_refusal_reason_starts_at_zero() {
    let text = Service::new(Config::default()).metrics();
    for kind in ["peer", "room"] {
        for reason in ["unknown_room", "rate_limited", "busy", "room_taken", "bad_message"] {
            let series = format!("specdeck_refused_total{{kind=\"{kind}\",reason=\"{reason}\"}}");
            assert_eq!(value(&text, &series), Some(0.0), "{series}");
        }
    }
}
