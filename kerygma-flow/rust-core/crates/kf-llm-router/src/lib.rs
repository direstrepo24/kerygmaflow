//! Embedded local Graph-RAG semantic router powered by `llama.cpp` (`llama-server` + Gemma 3 1B Metal).
//!
//! 100% on-device, zero external cloud APIs, zero Ollama dependency:
//! - Spawns and manages a local `llama-server` child process on `127.0.0.1:<port>`.
//! - Uses a lightweight stdlib HTTP/1.1 client (sub-millisecond overhead).
//! - Returns strict structured `RouterAction` JSON; Gemma NEVER generates free-form Scripture text—
//!   it only selects an action or citation that Rust resolves zero-copy from `RVR1960.kfb`.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LlmRouterError {
    #[error("llama-server binary not found in PATH or /opt/homebrew/bin")]
    BinaryNotFound,
    #[error("GGUF model not found at: {0}")]
    ModelNotFound(String),
    #[error("Failed to start llama-server: {0}")]
    SpawnFailed(String),
    #[error("llama-server did not become ready within timeout")]
    StartupTimeout,
    #[error("HTTP/JSON error: {0}")]
    RequestFailed(String),
}

/// Compact Graph-RAG context sent to Gemma 3 1B for semantic intent resolution.
#[derive(Debug, Clone)]
pub struct GraphRagContext {
    pub utterance: String,
    pub current_slide_title: String,
    pub next_slide_title: Option<String>,
    pub next_slide_keywords: Vec<String>,
    /// Short excerpt from the preacher's spoken manuscript corresponding to the current slide.
    pub current_notes_excerpt: Option<String>,
    /// Short excerpt from the preacher's spoken manuscript corresponding to the NEXT slide.
    pub next_notes_excerpt: Option<String>,
    pub active_passage_ref: Option<String>,
    /// True when the rolling window includes an explicit biblical cue ("la Escritura dice", "la palabra de Dios dice").
    pub has_biblical_intent: bool,
    /// Top candidate verses from the CSR sermon subgraph / `fst` index.
    pub candidate_verses: Vec<String>,
}

/// Strict action emitted by the local Graph-RAG router.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouterAction {
    NextSlide,
    PrevSlide,
    ReturnToSlide,
    /// Verified Scripture citation (e.g. "Juan 3:16") to be resolved zero-copy from `RVR1960.kfb`.
    ProjectVerse { reference: String },
    HighlightWord { word: String },
    None,
}

#[derive(Debug, Deserialize)]
struct RawRouterJson {
    action: String,
    #[serde(default, alias = "ref", alias = "verse", alias = "cita")]
    reference: Option<String>,
    #[serde(default, alias = "palabra")]
    word: Option<String>,
}

#[derive(Debug, Serialize)]
struct ResponseFormat<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    temperature: f32,
    max_tokens: u32,
    response_format: ResponseFormat<'a>,
}

#[derive(Debug, Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Debug, Deserialize)]
struct ChatChoiceMessage {
    content: String,
}

pub struct GemmaRouterHandle {
    port: u16,
    model_name: String,
    child: Option<Child>,
}

impl GemmaRouterHandle {
    /// Starts a managed local `llama-server` process with Metal GPU offload (`-ngl 99`).
    pub fn start(model_path: impl AsRef<Path>, port: u16) -> Result<Self, LlmRouterError> {
        let model_path = model_path.as_ref();
        if !model_path.exists() {
            return Err(LlmRouterError::ModelNotFound(
                model_path.to_string_lossy().to_string(),
            ));
        }

        let bin = find_llama_server().ok_or(LlmRouterError::BinaryNotFound)?;
        let model_name = model_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("gemma-3-1b-it")
            .to_string();

        let child = Command::new(&bin)
            .args([
                "-m",
                &model_path.to_string_lossy(),
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "-ngl",
                "99",
                "-c",
                "2048",
                "-t",
                "4",
                "--log-disable",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| LlmRouterError::SpawnFailed(e.to_string()))?;

        let mut handle = Self {
            port,
            model_name,
            child: Some(child),
        };

        // Wait up to 20s for Metal model load & /health -> 200 OK
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if handle.is_healthy() {
                return Ok(handle);
            }
            std::thread::sleep(Duration::from_millis(150));
        }

        handle.stop();
        Err(LlmRouterError::StartupTimeout)
    }

    pub fn model_name(&self) -> &str {
        &self.model_name
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn is_healthy(&self) -> bool {
        http_get_ok(self.port, "/health")
    }

    /// Runs a low-latency Graph-RAG semantic classification against local Gemma 3 1B.
    pub fn classify_intent(&self, ctx: &GraphRagContext) -> Result<RouterAction, LlmRouterError> {
        // Single `user` turn (native Gemma 3 IT template) + GBNF `json_object` constraint + calm rules.
        let mut prompt = String::from(concat!(
            "Eres un copiloto SERENO y preciso para predicación bíblica en vivo. Tu prioridad es NO distraer ni hacer cambios bruscos. Responde SOLO un JSON válido.\n",
            "Reglas estrictas:\n",
            "- Si el predicador cita, parafrasea o expresa la idea de un versículo bíblico (especialmente si dice 'la Escritura dice', 'la palabra de Dios dice', 'escrito está', 'recordemos' o coincide con alguno de los candidatos verificados), responde con una cita exacta de los candidatos, ej.: {\"action\":\"project_verse\",\"reference\":\"Efesios 6:12\"}. NUNCA inventes títulos ni libros.\n",
            "- Si hay un versículo activo en pantalla y el predicador ya terminó de leerlo y vuelve a desarrollar la idea de la diapositiva (o dice 'volvamos', 'seguimos', 'en la diapositiva'), responde: {\"action\":\"return_to_slide\"}.\n",
            "- Si introduce claramente el tema de la SIGUIENTE diapositiva (según su título o notas del manuscrito) o pide avanzar, responde: {\"action\":\"next_slide\"}.\n",
            "- Si pide ir atrás o a la diapositiva anterior, responde: {\"action\":\"prev_slide\"}.\n",
            "- Si solo está conversando o desarrollando la idea actual sin citar versículo ni cambiar de tema, responde SIEMPRE: {\"action\":\"none\"}.\n\n",
            "Ejemplos:\n",
            "Predicador: \"la Escritura dice que nuestra lucha no es contra personas sino contra huestes espirituales\" -> {\"action\":\"project_verse\",\"reference\":\"Efesios 6:12\"}\n",
            "Predicador: \"porque las armas de nuestra milicia no son carnales\" -> {\"action\":\"project_verse\",\"reference\":\"2 Corintios 10:4\"}\n",
            "Predicador: \"ahora pasemos al siguiente punto sobre la identidad\" -> {\"action\":\"next_slide\"}\n",
            "Predicador: \"volvamos a la diapositiva para ver el siguiente detalle\" -> {\"action\":\"return_to_slide\"}\n",
            "Predicador: \"hermanos, esto es muy importante para nuestra vida diaria\" -> {\"action\":\"none\"}\n\n",
            "Contexto actual:\n"
        ));

        prompt.push_str(&format!("- Diapositiva actual: {}\n", ctx.current_slide_title));
        if let Some(ref cur_notes) = ctx.current_notes_excerpt {
            if !cur_notes.is_empty() {
                prompt.push_str(&format!("- Notas manuscrito actual: {cur_notes}\n"));
            }
        }
        if let Some(ref next_t) = ctx.next_slide_title {
            prompt.push_str(&format!("- Siguiente diapositiva: {next_t}\n"));
        }
        if let Some(ref next_notes) = ctx.next_notes_excerpt {
            if !next_notes.is_empty() {
                prompt.push_str(&format!("- Notas manuscrito SIGUIENTE: {next_notes}\n"));
            }
        }
        if !ctx.next_slide_keywords.is_empty() {
            prompt.push_str(&format!(
                "- Palabras clave siguiente diapositiva: {}\n",
                ctx.next_slide_keywords.join(", ")
            ));
        }
        if let Some(ref active_ref) = ctx.active_passage_ref {
            prompt.push_str(&format!(
                "- Versículo activo en pantalla: {active_ref} (usa return_to_slide si el predicador ya volvió a explicar la diapositiva)\n"
            ));
        }
        if ctx.has_biblical_intent {
            prompt.push_str("- Señal de intención bíblica DETECTADA (el predicador anunció una cita o idea de la Escritura).\n");
        }
        if !ctx.candidate_verses.is_empty() {
            prompt.push_str("- Candidatos verificados del subgrafo del sermón / RVR1960 (elige la cita exacta si coincide con la idea):\n");
            for cand in ctx.candidate_verses.iter().take(5) {
                prompt.push_str(&format!("  * {cand}\n"));
            }
        }
        prompt.push_str(&format!(
            "\nPredicador: \"{}\" ->",
            ctx.utterance
        ));

        let req_body = ChatRequest {
            model: &self.model_name,
            messages: vec![ChatMessage {
                role: "user",
                content: prompt,
            }],
            temperature: 0.0,
            max_tokens: 48,
            response_format: ResponseFormat {
                kind: "json_object",
            },
        };

        let body_json = serde_json::to_string(&req_body)
            .map_err(|e| LlmRouterError::RequestFailed(e.to_string()))?;

        let raw_resp = http_post_json(self.port, "/v1/chat/completions", &body_json)?;
        let parsed: ChatResponse = serde_json::from_str(&raw_resp)
            .map_err(|e| LlmRouterError::RequestFailed(format!("Invalid chat response: {e} | raw={raw_resp}")))?;

        let content = parsed
            .choices
            .first()
            .map(|c| c.message.content.as_str())
            .unwrap_or("");

        Ok(parse_router_action(content))
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for GemmaRouterHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Parses a `RouterAction` from raw model output (tolerating optional markdown fences around JSON).
pub fn parse_router_action(raw: &str) -> RouterAction {
    let trimmed = raw.trim();
    let json_slice = match (trimmed.find('{'), trimmed.rfind('}')) {
        (Some(s), Some(e)) if e >= s => &trimmed[s..=e],
        _ => return RouterAction::None,
    };

    let Ok(parsed) = serde_json::from_str::<RawRouterJson>(json_slice) else {
        return RouterAction::None;
    };

    match parsed.action.to_ascii_lowercase().as_str() {
        "next_slide" => RouterAction::NextSlide,
        "prev_slide" => RouterAction::PrevSlide,
        "return_to_slide" => RouterAction::ReturnToSlide,
        "project_verse" => match parsed.reference {
            Some(r) if !r.trim().is_empty() => RouterAction::ProjectVerse {
                reference: r.trim().to_string(),
            },
            _ => RouterAction::None,
        },
        "highlight" => match parsed.word {
            Some(w) if !w.trim().is_empty() => RouterAction::HighlightWord {
                word: w.trim().to_string(),
            },
            _ => RouterAction::None,
        },
        _ => RouterAction::None,
    }
}

fn find_llama_server() -> Option<PathBuf> {
    let candidates = [
        "/opt/homebrew/bin/llama-server",
        "/usr/local/bin/llama-server",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in path_var.split(':') {
            let p = PathBuf::from(dir).join("llama-server");
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

fn http_get_ok(port: u16, path: &str) -> bool {
    let Ok(mut addrs) = ("127.0.0.1", port).to_socket_addrs() else {
        return false;
    };
    let Some(addr) = addrs.next() else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => std::str::from_utf8(&buf[..n])
            .map(|s| s.contains("200 OK"))
            .unwrap_or(false),
        _ => false,
    }
}

fn http_post_json(port: u16, path: &str, body: &str) -> Result<String, LlmRouterError> {
    let addr = ("127.0.0.1", port)
        .to_socket_addrs()
        .map_err(|e| LlmRouterError::RequestFailed(e.to_string()))?
        .next()
        .ok_or_else(|| LlmRouterError::RequestFailed("No localhost addr".to_string()))?;

    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800))
        .map_err(|e| LlmRouterError::RequestFailed(e.to_string()))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));

    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| LlmRouterError::RequestFailed(e.to_string()))?;

    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| LlmRouterError::RequestFailed(e.to_string()))?;

    if let Some(pos) = resp.find("\r\n\r\n") {
        let headers = &resp[..pos].to_ascii_lowercase();
        let body = &resp[pos + 4..];
        if headers.contains("transfer-encoding: chunked") {
            Ok(decode_chunked_body(body))
        } else {
            Ok(body.to_string())
        }
    } else {
        Err(LlmRouterError::RequestFailed("Malformed HTTP response".to_string()))
    }
}

fn decode_chunked_body(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(crlf) = rest.find("\r\n") {
        let len_hex = rest[..crlf].trim();
        let Ok(chunk_len) = usize::from_str_radix(len_hex, 16) else {
            break;
        };
        if chunk_len == 0 {
            break;
        }
        let data_start = crlf + 2;
        let data_end = (data_start + chunk_len).min(rest.len());
        out.push_str(&rest[data_start..data_end]);
        let next = (data_end + 2).min(rest.len());
        rest = &rest[next..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_strict_and_fenced_router_json() {
        assert_eq!(
            parse_router_action(r#"{"action":"project_verse","reference":"Juan 3:16"}"#),
            RouterAction::ProjectVerse {
                reference: "Juan 3:16".to_string()
            }
        );
        assert_eq!(
            parse_router_action("```json\n{\"action\":\"next_slide\"}\n```"),
            RouterAction::NextSlide
        );
        assert_eq!(
            parse_router_action(r#"{"action":"none"}"#),
            RouterAction::None
        );
    }
}
