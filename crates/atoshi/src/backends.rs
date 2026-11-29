//! User-selectable Decision Model backends:
//! - `distil`: Offline self-hosted Distil Labs SLM (GGUF via local `llama-server`)
//!   using SemIf single-pass letter-logit readout (`softmax(logits['A'..'P'] / T)`).
//! - `gemini`: Opt-in Google DeepMind `gemini-decision-1` via the Gemini Decisions API
//!   (`POST /v1beta/decisions`, 0 output tokens, calibrated choice probabilities).
//! - `embed`: Fast local `Model2Vec` static embeddings (`< 1 ms`).
//! - `auto`: Uses `distil` when local `llama-server` is reachable, else `embed` (100% offline).

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::time::Duration;

use atoshi_core::decision::{
    DecisionModel, EmbeddingDecider, LETTERS, SEMIF_SYSTEM_PROMPT, format_semif_prompt, softmax,
};
use serde_json::{Value, json};

use crate::{data, paths};

pub const DEFAULT_LLAMA_URL: &str = "http://127.0.0.1:8080";
pub const DEFAULT_CALIBRATION_TEMP: f32 = 1.85;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendMode {
    Auto,
    Distil,
    Gemini,
    Embed,
}

impl BackendMode {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "distil" | "local" | "offline" | "llama" => Some(Self::Distil),
            "gemini" | "gcp" | "google" | "cloud" => Some(Self::Gemini),
            "embed" | "model2vec" => Some(Self::Embed),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Distil => "distil",
            Self::Gemini => "gemini",
            Self::Embed => "embed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (Offline Distil SLM → Model2Vec)",
            Self::Distil => "Offline · Distil SLM (llama.cpp SemIf)",
            Self::Gemini => "Cloud · Google Gemini Decision 1",
            Self::Embed => "Offline · Model2Vec Static Embeddings",
        }
    }
}

fn backend_file() -> std::path::PathBuf {
    paths::data_dir().join("backend.txt")
}

/// Current user-selected backend mode (`ATOSHI_BACKEND` overrides `backend.txt`).
pub fn configured_mode() -> BackendMode {
    if let Ok(env_val) = std::env::var("ATOSHI_BACKEND")
        && let Some(mode) = BackendMode::parse(&env_val)
    {
        return mode;
    }
    fs::read_to_string(backend_file())
        .ok()
        .and_then(|s| BackendMode::parse(&s))
        .unwrap_or(BackendMode::Auto)
}

/// Persists the user's backend choice in `<data_dir>/backend.txt`.
pub fn set_mode(mode: BackendMode) -> Result<(), String> {
    let dir = paths::data_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(backend_file(), format!("{}\n", mode.name())).map_err(|e| e.to_string())
}

pub fn llama_url() -> String {
    std::env::var("ATOSHI_LLAMA_URL").unwrap_or_else(|_| DEFAULT_LLAMA_URL.to_string())
}

/// Fitted SemIf calibration temperature `T` (`calibration.json` or `ATOSHI_LLAMA_TEMP`).
pub fn calibration_temperature() -> f32 {
    if let Ok(raw) = std::env::var("ATOSHI_LLAMA_TEMP")
        && let Ok(t) = raw.parse::<f32>()
        && t > 0.0
    {
        return t;
    }
    let path = paths::data_dir().join("calibration.json");
    if let Ok(text) = fs::read_to_string(path)
        && let Ok(v) = serde_json::from_str::<Value>(&text)
        && let Some(t) = v.get("temperature").and_then(Value::as_f64)
        && t > 0.0
    {
        return t as f32;
    }
    DEFAULT_CALIBRATION_TEMP
}

/// Resolves a Gemini API key from `GEMINI_API_KEY`, `<data_dir>/gemini.key`, or `~/.config/gemini-api/config.yaml`.
pub fn gemini_api_key() -> Option<String> {
    if let Ok(k) = std::env::var("GEMINI_API_KEY") {
        let trimmed = k.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    if let Ok(k) = fs::read_to_string(paths::data_dir().join("gemini.key")) {
        let trimmed = k.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let cfg = std::path::PathBuf::from(home).join(".config/gemini-api/config.yaml");
        if let Ok(text) = fs::read_to_string(cfg) {
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("api_key:") {
                    let key = rest.trim().trim_matches(['"', '\'']).to_string();
                    if !key.is_empty() {
                        return Some(key);
                    }
                }
            }
        }
    }
    None
}

/// Checks if local `llama-server` is reachable on its TCP port.
pub fn distil_reachable(base_url: &str) -> bool {
    let Some((addr, _, _)) = parse_http_url(base_url) else { return false };
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

/// Resolves which concrete backend will execute right now, and whether titles must be redacted.
pub fn active_backend(override_mode: Option<BackendMode>) -> (BackendMode, String) {
    let mode = override_mode.unwrap_or_else(configured_mode);
    let url = llama_url();
    match mode {
        BackendMode::Auto => {
            if distil_reachable(&url) {
                (BackendMode::Distil, format!("Offline · Distil SLM ({url})"))
            } else {
                (BackendMode::Embed, "Offline · Model2Vec (potion-base-8M)".into())
            }
        }
        BackendMode::Distil => (BackendMode::Distil, format!("Offline · Distil SLM ({url})")),
        BackendMode::Gemini => (BackendMode::Gemini, "Cloud · Google Gemini Decision 1 (v1beta)".into()),
        BackendMode::Embed => (BackendMode::Embed, "Offline · Model2Vec (potion-base-8M)".into()),
    }
}

/// Dispatches `DecisionModel::decide` to the active backend, falling back cleanly to
/// local `Model2Vec` or uniform weights if a server is unreachable.
pub struct ActiveDecider {
    pub resolved: BackendMode,
    pub llama_url: String,
    pub temperature: f32,
}

impl ActiveDecider {
    pub fn current(override_mode: Option<BackendMode>) -> Self {
        let (resolved, _) = active_backend(override_mode);
        Self {
            resolved,
            llama_url: llama_url(),
            temperature: calibration_temperature(),
        }
    }

    pub fn is_cloud(&self) -> bool {
        self.resolved == BackendMode::Gemini
    }
}

impl DecisionModel for ActiveDecider {
    fn decide(&self, state: &str, question: &str, options: &[&str]) -> Vec<f32> {
        if options.is_empty() {
            return Vec::new();
        }
        match self.resolved {
            BackendMode::Distil => {
                if let Ok(probs) = call_distil_llama(&self.llama_url, self.temperature, state, question, options) {
                    return probs;
                }
            }
            BackendMode::Gemini => {
                if let Ok(probs) = call_gemini_decision(state, question, options) {
                    return probs;
                }
            }
            BackendMode::Embed | BackendMode::Auto => {}
        }
        if let Some((model, _)) = data::topic_model() {
            return EmbeddingDecider { model, temperature: 0.05 }.decide(state, question, options);
        }
        vec![1.0 / options.len() as f32; options.len()]
    }
}

/// Calls a locally running `llama-server` (`/v1/chat/completions`) and extracts
/// single-pass SemIf letter logits (`A`..`P`).
pub fn call_distil_llama(
    base_url: &str,
    temperature: f32,
    state: &str,
    question: &str,
    options: &[&str],
) -> Result<Vec<f32>, String> {
    if options.len() > LETTERS.len() {
        return Err(format!("at most {} options supported", LETTERS.len()));
    }
    let (addr, host_header, base_path) =
        parse_http_url(base_url).ok_or_else(|| format!("invalid ATOSHI_LLAMA_URL: {base_url}"))?;
    let endpoint = format!("{}/v1/chat/completions", base_path.trim_end_matches('/'));
    let payload = json!({
        "model": "distil-atoshi",
        "messages": [
            {"role": "system", "content": SEMIF_SYSTEM_PROMPT},
            {"role": "user", "content": format_semif_prompt(state, question, options)},
        ],
        "temperature": 0.0,
        "max_tokens": 1,
        "logprobs": true,
        "top_logprobs": 16,
        "chat_template_kwargs": {"enable_thinking": false}
    });
    let body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    let request = format!(
        "POST {endpoint} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(300))
        .map_err(|e| format!("llama-server not reachable at {base_url}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    exchange_semif_http(&mut stream, &request, &body, options.len(), temperature)
}

fn exchange_semif_http<S: Read + Write>(
    stream: &mut S,
    request_head: &str,
    body: &[u8],
    num_options: usize,
    temperature: f32,
) -> Result<Vec<f32>, String> {
    stream
        .write_all(request_head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let response_body = extract_http_body(&raw)?;
    let json_resp: Value =
        serde_json::from_slice(&response_body).map_err(|e| format!("invalid JSON from llama-server: {e}"))?;
    parse_semif_llama_response(&json_resp, num_options, temperature)
}

/// Extracts SemIf option probabilities from an OpenAI-compatible chat completion response.
pub fn parse_semif_llama_response(resp: &Value, num_options: usize, temperature: f32) -> Result<Vec<f32>, String> {
    let choice = resp
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .ok_or("missing choices[0] in llama-server response")?;

    if let Some(top) = choice
        .pointer("/logprobs/content/0/top_logprobs")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
    {
        let mut found: Vec<Option<f32>> = vec![None; num_options];
        let mut min_lp = 0.0f32;
        for item in top {
            let Some(tok) = item.get("token").and_then(Value::as_str) else { continue };
            let Some(lp) = item.get("logprob").and_then(Value::as_f64) else { continue };
            let lp = lp as f32;
            min_lp = min_lp.min(lp);
            let trimmed = tok.trim();
            if trimmed.len() == 1
                && let Some(ch) = trimmed.chars().next()
                && let Some(idx) = LETTERS[..num_options].iter().position(|&l| l == ch)
            {
                found[idx] = Some(found[idx].map_or(lp, |prev| prev.max(lp)));
            }
        }
        if found.iter().any(Option::is_some) {
            let floor = min_lp - 8.0;
            let logits: Vec<f32> = found.into_iter().map(|v| v.unwrap_or(floor)).collect();
            return Ok(softmax(&logits, temperature));
        }
    }

    let content = choice
        .pointer("/message/content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let first_letter = content.chars().find(|c| c.is_ascii_uppercase());
    if let Some(ch) = first_letter
        && let Some(idx) = LETTERS[..num_options].iter().position(|&l| l == ch)
    {
        let mut logits = vec![0.0f32; num_options];
        logits[idx] = 3.0;
        return Ok(softmax(&logits, 1.0));
    }
    Err(format!("llama-server output `{content}` did not match option letters A..{}", LETTERS[num_options - 1]))
}

/// Builds the official `POST /v1beta/decisions` request body for `gemini-decision-1`.
pub fn build_gemini_decision_request(state: &str, question: &str, options: &[&str]) -> Value {
    let mut criteria = serde_json::Map::new();
    for (idx, option) in options.iter().enumerate() {
        criteria.insert(format!("opt_{idx:02}"), Value::String((*option).to_string()));
    }
    json!({
        "model": "gemini-decision-1",
        "input": state,
        "questions": {
            "atoshi_choice": {
                "type": "choice",
                "instructions": question,
                "criteria": criteria,
            }
        }
    })
}

/// Parses calibrated probabilities from a `gemini-decision-1` response.
pub fn parse_gemini_decision_response(resp: &Value, num_options: usize) -> Result<Vec<f32>, String> {
    if let Some(err) = resp.get("error") {
        return Err(format!("Gemini Decisions API error: {err}"));
    }
    let answer = resp
        .pointer("/answers/atoshi_choice")
        .ok_or("missing answers.atoshi_choice in Gemini Decision 1 response")?;
    if let Some(probs_obj) = answer.get("probabilities").and_then(Value::as_object) {
        let mut probs: Vec<f32> = (0..num_options)
            .map(|idx| {
                probs_obj
                    .get(&format!("opt_{idx:02}"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32
            })
            .collect();
        let sum: f32 = probs.iter().sum();
        if sum > 0.0 {
            probs.iter_mut().for_each(|p| *p /= sum);
            return Ok(probs);
        }
    }
    if let Some(choice_key) = answer.get("choice").and_then(Value::as_str)
        && let Some(idx) = choice_key.strip_prefix("opt_").and_then(|s| s.parse::<usize>().ok())
        && idx < num_options
    {
        let mut probs = vec![0.02 / (num_options.saturating_sub(1).max(1) as f32); num_options];
        probs[idx] = 0.98;
        return Ok(probs);
    }
    Err("Gemini Decision 1 response carried neither probabilities nor a valid choice".into())
}

/// Calls Google DeepMind's `gemini-decision-1` (`POST /v1beta/decisions`).
/// Passes the API key and JSON body over `curl --config -` stdin so neither
/// credentials nor state appear in `ps` arguments.
pub fn call_gemini_decision(state: &str, question: &str, options: &[&str]) -> Result<Vec<f32>, String> {
    let api_key = gemini_api_key()
        .ok_or("GEMINI_API_KEY is not set (export GEMINI_API_KEY or write it to <data_dir>/gemini.key)")?;
    let endpoint = std::env::var("ATOSHI_GEMINI_DECISIONS_URL")
        .unwrap_or_else(|_| "https://generativelanguage.googleapis.com/v1beta/decisions".to_string());
    let req_body = build_gemini_decision_request(state, question, options).to_string();
    let curl_cfg = format!(
        "url = \"{}\"\nrequest = \"POST\"\nheader = \"x-goog-api-key: {}\"\nheader = \"Content-Type: application/json\"\ndata-raw = \"{}\"\n",
        escape_curl(&endpoint),
        escape_curl(&api_key),
        escape_curl(&req_body),
    );
    let mut child = Command::new("/usr/bin/curl")
        .args(["-sS", "--max-time", "8", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to invoke curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(curl_cfg.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("curl failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let resp: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("invalid Gemini JSON: {e}"))?;
    parse_gemini_decision_response(&resp, options.len())
}

fn escape_curl(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn parse_http_url(url: &str) -> Option<(SocketAddr, String, String)> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => rest.split_at(idx),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return None;
    }
    let has_port = if let Some((_, tail)) = authority.strip_prefix('[').and_then(|s| s.split_once(']')) {
        tail.starts_with(':')
    } else {
        authority.contains(':')
    };
    let host_port = if has_port {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    let addr = host_port.to_socket_addrs().ok()?.next()?;
    Some((addr, authority.to_string(), path.to_string()))
}

fn extract_http_body(raw: &[u8]) -> Result<Vec<u8>, String> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response from llama-server".to_string())?;
    let head = String::from_utf8_lossy(&raw[..sep]);
    let status_line = head.lines().next().unwrap_or_default();
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("malformed HTTP status line from llama-server: `{status_line}`"))?;
    let headers_lower = head.to_ascii_lowercase();
    let raw_body = &raw[sep + 4..];
    let body = if headers_lower.contains("transfer-encoding: chunked") {
        decode_chunked(raw_body).ok_or_else(|| "truncated chunked response from llama-server".to_string())?
    } else {
        raw_body.to_vec()
    };
    if !(200..300).contains(&status_code) {
        let preview: String = String::from_utf8_lossy(&body).chars().take(160).collect();
        return Err(format!("llama-server HTTP {status_code}: {}", preview.trim()));
    }
    Ok(body)
}

fn decode_chunked(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_str = std::str::from_utf8(&rest[..line_end]).ok()?.split(';').next()?.trim();
        let size = usize::from_str_radix(size_str, 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            break;
        }
        if rest.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    #[test]
    fn parses_llama_server_semif_top_logprobs_with_temperature() {
        let sample = json!({
            "choices": [{
                "message": {"role": "assistant", "content": "C"},
                "logprobs": {
                    "content": [{
                        "token": "C",
                        "logprob": -0.10,
                        "top_logprobs": [
                            {"token": "C", "logprob": -0.10},
                            {"token": "B", "logprob": -2.40},
                            {"token": "A", "logprob": -3.80},
                            {"token": "D", "logprob": -5.10}
                        ]
                    }]
                }
            }]
        });
        let probs = parse_semif_llama_response(&sample, 4, 1.0).unwrap();
        assert_eq!(probs.len(), 4);
        assert!((probs.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(probs[2] > 0.85 && probs[1] > probs[0] && probs[0] > probs[3], "{probs:?}");
    }

    #[test]
    fn distil_llama_http_framing_and_chunked_decoding_round_trip() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            let n = server.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
            let body = br#"{"choices":[{"message":{"content":"B"},"logprobs":{"content":[{"token":"B","logprob":-0.05,"top_logprobs":[{"token":"B","logprob":-0.05},{"token":"A","logprob":-3.2}]}]}}]}"#;
            let chunk = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n", body.len(), std::str::from_utf8(body).unwrap());
            let _ = server.write_all(chunk.as_bytes());
        });
        let body = br#"{"model":"distil-atoshi"}"#;
        let head = format!(
            "POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        let probs = exchange_semif_http(&mut client, &head, body, 2, 1.0).unwrap();
        assert!(probs[1] > 0.90, "{probs:?}");
    }

    #[test]
    fn gemini_decision_request_and_response_round_trip() {
        let req = build_gemini_decision_request("state", "which task?", &["Debugging", "Shopping"]);
        assert_eq!(req["model"], "gemini-decision-1");
        assert_eq!(req["questions"]["atoshi_choice"]["criteria"]["opt_00"], "Debugging");
        let resp = json!({
            "answers": {
                "atoshi_choice": {
                    "type": "choice",
                    "choice": "opt_00",
                    "probabilities": {"opt_00": 0.94, "opt_01": 0.06},
                    "confidence": 0.94
                }
            }
        });
        let probs = parse_gemini_decision_response(&resp, 2).unwrap();
        assert!((probs[0] - 0.94).abs() < 1e-4 && (probs[1] - 0.06).abs() < 1e-4);
    }

    #[test]
    fn non_200_http_status_and_ipv6_urls_are_handled_cleanly() {
        let err = extract_http_body(b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\n\r\n{\"error\":\"loading model\"}")
            .unwrap_err();
        assert!(err.contains("HTTP 503") && err.contains("loading model"), "{err}");

        let (v6_port, host_p, path_p) = parse_http_url("http://[::1]:8080/v1").expect("IPv6 with port");
        assert_eq!((v6_port.port(), host_p.as_str(), path_p.as_str()), (8080, "[::1]:8080", "/v1"));
        let (v6_default, _, _) = parse_http_url("http://[::1]").expect("IPv6 default port");
        assert_eq!(v6_default.port(), 80);
        assert!((DEFAULT_CALIBRATION_TEMP - 1.85).abs() < 1e-5);
    }
}
