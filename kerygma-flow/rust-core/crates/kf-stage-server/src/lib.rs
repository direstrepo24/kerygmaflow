//! Local Wi-Fi projection server (`axum` + WebSocket `/ws` + self-contained `/stage` HTML + QR matrix).

mod control_html;
mod stage_html;

use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use kf_domain::ThemeConfig;
use qrcode::{Color as QrColor, QrCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{broadcast, oneshot};

#[derive(Debug, Error)]
pub enum StageServerError {
    #[error("Failed to bind TCP listener on port {port}: {msg}")]
    Bind { port: u16, msg: String },
    #[error("QR generation failed: {0}")]
    Qr(String),
    #[error("Runtime error: {0}")]
    Runtime(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageVerseDto {
    pub verse: u16,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageOriginalStudyDto {
    pub spanish: String,
    pub original: String,
    pub transliteration: String,
    pub strong: String,
    pub language: String,
    pub meaning: String,
}

/// Complete lightweight stage state pushed over WebSocket to `/stage` browsers (< 15ms LAN).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageBroadcastPayload {
    pub translation: String,
    pub scene_title: String,
    pub scene_subtitle: String,
    pub image_url: Option<String>,
    pub passage_ref: Option<String>,
    pub verses: Vec<StageVerseDto>,
    pub highlighted_words: Vec<u16>,
    pub theme: ThemeConfig,
    #[serde(default)]
    pub original_study: Option<StageOriginalStudyDto>,
}

#[derive(Debug, Clone)]
pub struct StageServerInfo {
    pub url: String,
    pub port: u16,
    pub qr_size: u32,
    /// Flattened row-major `qr_size * qr_size` boolean grid (`true` = dark module).
    pub qr_modules: Vec<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteSceneDto {
    pub index: u32,
    pub title: String,
    pub media_kind: String,
    pub subtitle: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteSuggestionDto {
    pub start_id: u32,
    pub end_id: u32,
    pub reference_label: String,
    pub preview_text: String,
    pub in_sermon: bool,
}

/// Optional bidirectional controller allowing `/control` mobile browsers to drive the live session.
pub trait RemoteController: Send + Sync {
    fn scenes(&self) -> Vec<RemoteSceneDto>;
    fn search(&self, query: &str) -> Vec<RemoteSuggestionDto>;
    fn next_slide(&self) -> Result<(), String>;
    fn prev_slide(&self) -> Result<(), String>;
    fn jump_slide(&self, index: u32) -> Result<(), String>;
    fn clear_overlay(&self) -> Result<(), String>;
    fn project_ids(&self, start_id: u32, end_id: u32) -> Result<(), String>;
    fn toggle_freeze(&self) -> Result<bool, String>;
    fn toggle_blackout(&self) -> Result<bool, String>;
}

struct SharedState {
    latest_json: RwLock<String>,
    tx: broadcast::Sender<String>,
    assets_dir: Option<PathBuf>,
    controller: Option<Arc<dyn RemoteController>>,
}

pub struct StageServerHandle {
    info: StageServerInfo,
    shared: Arc<SharedState>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl StageServerHandle {
    /// Starts the local `axum` + WebSocket server on a background Tokio runtime thread.
    pub fn start(
        bind_port: u16,
        initial: StageBroadcastPayload,
    ) -> Result<Self, StageServerError> {
        Self::start_with_assets(bind_port, initial, None)
    }

    pub fn start_with_assets(
        bind_port: u16,
        initial: StageBroadcastPayload,
        assets_dir: Option<PathBuf>,
    ) -> Result<Self, StageServerError> {
        Self::start_with_controller(bind_port, initial, assets_dir, None)
    }

    pub fn start_with_controller(
        bind_port: u16,
        initial: StageBroadcastPayload,
        assets_dir: Option<PathBuf>,
        controller: Option<Arc<dyn RemoteController>>,
    ) -> Result<Self, StageServerError> {
        let initial_json = serde_json::to_string(&initial)
            .map_err(|e| StageServerError::Runtime(e.to_string()))?;

        let (tx, _rx) = broadcast::channel::<String>(64);
        let shared = Arc::new(SharedState {
            latest_json: RwLock::new(initial_json),
            tx,
            assets_dir,
            controller,
        });

        let (ready_tx, ready_rx) = oneshot::channel::<Result<u16, String>>();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let shared_srv = Arc::clone(&shared);

        let thread = thread::Builder::new()
            .name("kf-stage-server".to_string())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };

                rt.block_on(async move {
                    let addr = SocketAddr::from(([0, 0, 0, 0], bind_port));
                    let listener = match tokio::net::TcpListener::bind(addr).await {
                        Ok(l) => l,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                    };

                    let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(bind_port);
                    let _ = ready_tx.send(Ok(actual_port));

                    let app = Router::new()
                        .route("/", get(serve_stage_html))
                        .route("/stage", get(serve_stage_html))
                        .route("/control", get(serve_control_html))
                        .route("/api/scenes", get(api_scenes))
                        .route("/api/search", get(api_search))
                        .route("/api/next", post(api_next))
                        .route("/api/prev", post(api_prev))
                        .route("/api/jump", post(api_jump))
                        .route("/api/clear", post(api_clear))
                        .route("/api/project", post(api_project))
                        .route("/api/freeze", post(api_freeze))
                        .route("/api/blackout", post(api_blackout))
                        .route("/assets/*file", get(serve_asset))
                        .route("/ws", get(ws_handler))
                        .route("/health", get(|| async { "ok" }))
                        .with_state(shared_srv);

                    let _ = axum::serve(listener, app)
                        .with_graceful_shutdown(async {
                            let _ = shutdown_rx.await;
                        })
                        .await;
                });
            })
            .map_err(|e| StageServerError::Runtime(e.to_string()))?;

        let actual_port = ready_rx
            .blocking_recv()
            .map_err(|e| StageServerError::Runtime(e.to_string()))?
            .map_err(|msg| StageServerError::Bind {
                port: bind_port,
                msg,
            })?;

        let lan_ip = detect_lan_ip().unwrap_or_else(|| "127.0.0.1".to_string());
        let url = format!("http://{lan_ip}:{actual_port}/stage");
        let (qr_size, qr_modules) = build_qr_matrix(&url)?;

        Ok(Self {
            info: StageServerInfo {
                url,
                port: actual_port,
                qr_size,
                qr_modules,
            },
            shared,
            shutdown_tx: Some(shutdown_tx),
            thread: Some(thread),
        })
    }

    pub fn info(&self) -> &StageServerInfo {
        &self.info
    }

    /// Broadcasts a new stage state snapshot to all connected `/stage` WebSocket clients.
    pub fn publish(&self, payload: &StageBroadcastPayload) {
        if let Ok(json) = serde_json::to_string(payload) {
            if let Ok(mut guard) = self.shared.latest_json.write() {
                *guard = json.clone();
            }
            let _ = self.shared.tx.send(json);
        }
    }

    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for StageServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

async fn serve_stage_html() -> Html<&'static str> {
    Html(stage_html::STAGE_HTML)
}

async fn serve_control_html() -> Html<&'static str> {
    Html(control_html::CONTROL_HTML)
}

#[derive(Deserialize)]
struct SearchParams {
    q: Option<String>,
}

#[derive(Deserialize)]
struct JumpBody {
    index: u32,
}

#[derive(Deserialize)]
struct ProjectBody {
    start_id: u32,
    end_id: u32,
}

async fn api_scenes(State(state): State<Arc<SharedState>>) -> Json<Vec<RemoteSceneDto>> {
    let list = state
        .controller
        .as_ref()
        .map(|c| c.scenes())
        .unwrap_or_default();
    Json(list)
}

async fn api_search(
    Query(params): Query<SearchParams>,
    State(state): State<Arc<SharedState>>,
) -> Json<Vec<RemoteSuggestionDto>> {
    let q = params.q.unwrap_or_default();
    let list = state
        .controller
        .as_ref()
        .map(|c| c.search(&q))
        .unwrap_or_default();
    Json(list)
}

async fn api_next(State(state): State<Arc<SharedState>>) -> StatusCode {
    if let Some(c) = state.controller.as_ref() {
        let _ = c.next_slide();
    }
    StatusCode::OK
}

async fn api_prev(State(state): State<Arc<SharedState>>) -> StatusCode {
    if let Some(c) = state.controller.as_ref() {
        let _ = c.prev_slide();
    }
    StatusCode::OK
}

async fn api_jump(
    State(state): State<Arc<SharedState>>,
    Json(body): Json<JumpBody>,
) -> StatusCode {
    if let Some(c) = state.controller.as_ref() {
        let _ = c.jump_slide(body.index);
    }
    StatusCode::OK
}

async fn api_clear(State(state): State<Arc<SharedState>>) -> StatusCode {
    if let Some(c) = state.controller.as_ref() {
        let _ = c.clear_overlay();
    }
    StatusCode::OK
}

async fn api_project(
    State(state): State<Arc<SharedState>>,
    Json(body): Json<ProjectBody>,
) -> StatusCode {
    if let Some(c) = state.controller.as_ref() {
        let _ = c.project_ids(body.start_id, body.end_id);
    }
    StatusCode::OK
}

async fn api_freeze(State(state): State<Arc<SharedState>>) -> StatusCode {
    if let Some(c) = state.controller.as_ref() {
        let _ = c.toggle_freeze();
    }
    StatusCode::OK
}

async fn api_blackout(State(state): State<Arc<SharedState>>) -> StatusCode {
    if let Some(c) = state.controller.as_ref() {
        let _ = c.toggle_blackout();
    }
    StatusCode::OK
}

async fn serve_asset(
    AxumPath(rel_path): AxumPath<String>,
    State(state): State<Arc<SharedState>>,
) -> impl IntoResponse {
    if rel_path.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(ref root) = state.assets_dir else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let full = root.join(&rel_path);
    match tokio::fs::read(&full).await {
        Ok(bytes) => {
            let mime = if rel_path.ends_with(".jpg") || rel_path.ends_with(".jpeg") {
                "image/jpeg"
            } else if rel_path.ends_with(".webp") {
                "image/webp"
            } else {
                "image/png"
            };
            ([(header::CONTENT_TYPE, mime)], bytes).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<SharedState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: Arc<SharedState>) {
    // 1. Send latest snapshot immediately upon connect.
    let initial = state
        .latest_json
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();
    if !initial.is_empty() && socket.send(Message::Text(initial)).await.is_err() {
        return;
    }

    // 2. Stream live updates.
    let mut rx = state.tx.subscribe();
    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(json) => {
                        if socket.send(Message::Text(json)).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

fn detect_lan_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // Does not send any network packets; simply asks the OS routing table for the active LAN interface.
    socket.connect("10.255.255.255:1").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    if ip.is_loopback() {
        None
    } else {
        Some(ip.to_string())
    }
}

fn build_qr_matrix(url: &str) -> Result<(u32, Vec<bool>), StageServerError> {
    let code = QrCode::new(url.as_bytes()).map_err(|e| StageServerError::Qr(e.to_string()))?;
    let size = code.width() as u32;
    let modules = code
        .into_colors()
        .into_iter()
        .map(|c| matches!(c, QrColor::Dark))
        .collect();
    Ok((size, modules))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use kf_domain::TemplateId;

    use super::*;

    #[test]
    fn starts_local_stage_server_serves_html_and_generates_qr() {
        let initial = StageBroadcastPayload {
            translation: "RVR1960".to_string(),
            scene_title: "Cristo, Cabeza y Pastor".to_string(),
            scene_subtitle: "Efesios 1:22-23".to_string(),
            image_url: None,
            passage_ref: None,
            verses: vec![],
            highlighted_words: vec![],
            theme: ThemeConfig::for_template(TemplateId::CinematicStory),
            original_study: None,
        };

        let server = StageServerHandle::start(0, initial.clone()).unwrap();
        let info = server.info();
        assert!(info.url.ends_with("/stage"));
        assert!(info.qr_size >= 21);
        assert_eq!(info.qr_modules.len(), (info.qr_size * info.qr_size) as usize);

        // Verify HTTP GET /stage returns 200 OK with KerygmaFlow HTML
        let mut stream = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
        stream
            .write_all(b"GET /stage HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains("KerygmaFlow Stage"));

        // Publish update (should never panic even with 0 WS subscribers)
        server.publish(&initial);
        server.stop();
    }
}
