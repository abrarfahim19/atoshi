//! Optional, opt-in External Analyst (BYOK) chat providers for Ask Twin:
//! Google Gemini, Anthropic Claude, OpenAI ChatGPT, or any OpenAI-compatible API.
//!
//! Security & privacy invariants:
//! - Default mode is `Local` (100% offline Atoshi SLM, zero network calls).
//! - Cloud providers require explicit user opt-in (`risk_accepted = true`) + user API key.
//! - Keys are stored atomically (`0600`) in `<data_dir>/chat_provider.json` and NEVER
//!   echoed back to HTML/JS (`safe_ui_json` exposes only a masked hint).
//! - Credentials are passed to `/usr/bin/curl --config -` over stdin so keys never
//!   appear in process listings (`ps`).

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

use atoshi_core::insights::{ChatTurn, TwinDigest};
use serde_json::{Value, json};

use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatProviderKind {
    Local,
    Gemini,
    Claude,
    OpenAI,
    Custom,
}

impl ChatProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Gemini => "gemini",
            Self::Claude => "claude",
            Self::OpenAI => "openai",
            Self::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "local" | "slm" | "offline" => Ok(Self::Local),
            "gemini" | "google" => Ok(Self::Gemini),
            "claude" | "anthropic" => Ok(Self::Claude),
            "openai" | "chatgpt" | "gpt" => Ok(Self::OpenAI),
            "custom" | "openai-compatible" | "openrouter" => Ok(Self::Custom),
            other => Err(format!(
                "unknown provider `{other}` (expected local, gemini, claude, openai, or custom)"
            )),
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Local => "Local SLM (Private · On-Device)",
            Self::Gemini => "Google Gemini",
            Self::Claude => "Anthropic Claude",
            Self::OpenAI => "OpenAI ChatGPT",
            Self::Custom => "Custom OpenAI-Compatible API",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Local => "atoshi-qwen3-0.6b",
            Self::Gemini => "gemini-3.8-flash",
            Self::Claude => "claude-sonnet-4-5",
            Self::OpenAI => "gpt-4o-mini",
            Self::Custom => "gpt-4o-mini",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::Local => "",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Claude => "https://api.anthropic.com",
            Self::OpenAI => "https://api.openai.com/v1",
            Self::Custom => "https://openrouter.ai/api/v1",
        }
    }

    pub fn is_cloud(self) -> bool {
        self != Self::Local
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatProviderConfig {
    pub provider: ChatProviderKind,
    pub api_key: String,
    pub model: String,
    pub base_url: String,
    pub risk_accepted: bool,
}

impl Default for ChatProviderConfig {
    fn default() -> Self {
        Self {
            provider: ChatProviderKind::Local,
            api_key: String::new(),
            model: String::new(),
            base_url: String::new(),
            risk_accepted: false,
        }
    }
}

impl ChatProviderConfig {
    pub fn effective_model(&self) -> String {
        let normalized = normalize_model(self.provider, &self.model);
        if normalized.is_empty() {
            self.provider.default_model().to_string()
        } else {
            normalized
        }
    }

    pub fn effective_base_url(&self) -> &str {
        if self.base_url.trim().is_empty() {
            self.provider.default_base_url()
        } else {
            self.base_url.trim().trim_end_matches('/')
        }
    }

    pub fn is_cloud_ready(&self) -> bool {
        self.provider.is_cloud() && self.risk_accepted && !self.api_key.trim().is_empty()
    }

    pub fn active_label(&self, local_backend_label: &str) -> String {
        if self.is_cloud_ready() {
            format!("Cloud · {} ({})", self.provider.display_name(), self.effective_model())
        } else {
            local_backend_label.to_string()
        }
    }

    /// Sanitized JSON sent to the Dashboard UI (`window.ATOSHI.provider`).
    /// Never contains the raw `api_key`.
    pub fn safe_ui_json(&self, local_backend_label: &str) -> Value {
        json!({
            "provider": self.provider.as_str(),
            "display_name": self.provider.display_name(),
            "active_label": self.active_label(local_backend_label),
            "is_cloud": self.is_cloud_ready(),
            "has_key": !self.api_key.trim().is_empty(),
            "key_hint": mask_api_key(&self.api_key),
            "model": self.model,
            "effective_model": self.effective_model(),
            "base_url": self.base_url,
            "risk_accepted": self.risk_accepted,
            "catalog": [
                {
                    "id": "local",
                    "name": "Local SLM (Private)",
                    "default_model": ChatProviderKind::Local.default_model(),
                    "default_base_url": "",
                    "key_placeholder": "No API key required — 100% offline",
                    "is_cloud": false
                },
                {
                    "id": "gemini",
                    "name": "Google Gemini",
                    "default_model": ChatProviderKind::Gemini.default_model(),
                    "default_base_url": ChatProviderKind::Gemini.default_base_url(),
                    "key_placeholder": "AIza... or AQ.... Gemini API key",
                    "is_cloud": true
                },
                {
                    "id": "claude",
                    "name": "Anthropic Claude",
                    "default_model": ChatProviderKind::Claude.default_model(),
                    "default_base_url": ChatProviderKind::Claude.default_base_url(),
                    "key_placeholder": "sk-ant-...",
                    "is_cloud": true
                },
                {
                    "id": "openai",
                    "name": "OpenAI ChatGPT",
                    "default_model": ChatProviderKind::OpenAI.default_model(),
                    "default_base_url": ChatProviderKind::OpenAI.default_base_url(),
                    "key_placeholder": "sk-...",
                    "is_cloud": true
                },
                {
                    "id": "custom",
                    "name": "Custom (OpenAI-API)",
                    "default_model": ChatProviderKind::Custom.default_model(),
                    "default_base_url": ChatProviderKind::Custom.default_base_url(),
                    "key_placeholder": "Bearer token for OpenRouter, Groq, DeepSeek...",
                    "is_cloud": true
                }
            ]
        })
    }

    pub fn to_disk_json(&self) -> Value {
        json!({
            "provider": self.provider.as_str(),
            "api_key": self.api_key,
            "model": self.model,
            "base_url": self.base_url,
            "risk_accepted": self.risk_accepted,
        })
    }

    pub fn from_disk_json(v: &Value) -> Self {
        let provider = v
            .get("provider")
            .and_then(Value::as_str)
            .and_then(|s| ChatProviderKind::parse(s).ok())
            .unwrap_or(ChatProviderKind::Local);
        let raw_model = v.get("model").and_then(Value::as_str).unwrap_or_default();
        Self {
            provider,
            api_key: clean_secret(v.get("api_key").and_then(Value::as_str).unwrap_or_default()),
            model: normalize_model(provider, raw_model),
            base_url: v.get("base_url").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
            risk_accepted: v.get("risk_accepted").and_then(Value::as_bool).unwrap_or(false),
        }
    }
}

/// Normalizes user-entered model names so macOS auto-capitalization (`Gemini-3.8-flash`)
/// or pasted resource prefixes (`models/gemini-3.8-flash`) never break cloud API calls.
pub fn normalize_model(provider: ChatProviderKind, raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match provider {
        ChatProviderKind::Gemini => {
            let lower = trimmed.to_ascii_lowercase();
            let stripped = lower
                .strip_prefix("publishers/google/models/")
                .or_else(|| lower.strip_prefix("models/"))
                .unwrap_or(&lower);
            stripped.trim().to_string()
        }
        ChatProviderKind::Claude | ChatProviderKind::OpenAI => trimmed.to_ascii_lowercase(),
        ChatProviderKind::Local | ChatProviderKind::Custom => trimmed.to_string(),
    }
}

fn clean_secret(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

fn config_path() -> PathBuf {
    paths::data_dir().join("chat_provider.json")
}

pub fn load_config() -> ChatProviderConfig {
    let Ok(bytes) = std::fs::read(config_path()) else {
        return ChatProviderConfig::default();
    };
    serde_json::from_slice::<Value>(&bytes)
        .map(|v| ChatProviderConfig::from_disk_json(&v))
        .unwrap_or_default()
}

pub fn validate_config(cfg: &ChatProviderConfig) -> Result<(), String> {
    if cfg.provider.is_cloud() {
        if !cfg.risk_accepted {
            return Err(
                "explicit privacy risk acknowledgement is required before activating a third-party cloud AI provider"
                    .into(),
            );
        }
        if cfg.api_key.trim().is_empty() {
            return Err(format!("an API key is required for {}", cfg.provider.display_name()));
        }
        if cfg.provider == ChatProviderKind::Custom && cfg.effective_base_url().is_empty() {
            return Err("a base URL is required for Custom OpenAI-Compatible API".into());
        }
    }
    Ok(())
}

pub fn save_config(cfg: &ChatProviderConfig) -> Result<(), String> {
    validate_config(cfg)?;
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create data dir: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut bytes = serde_json::to_vec_pretty(&cfg.to_disk_json()).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    std::fs::write(&tmp, &bytes).map_err(|e| format!("write provider config: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &path).map_err(|e| format!("save provider config: {e}"))
}

/// Computes the candidate `ChatProviderConfig` for a `POST /api/provider` payload
/// without writing it to disk yet (so callers can enforce 2FA before persisting).
pub fn preview_update(req: &Value) -> Result<ChatProviderConfig, String> {
    let mut cfg = load_config();
    if let Some(p) = req.get("provider").and_then(Value::as_str) {
        cfg.provider = ChatProviderKind::parse(p)?;
    }
    if req.get("clear_key").and_then(Value::as_bool).unwrap_or(false) {
        cfg.api_key.clear();
        if cfg.provider.is_cloud() {
            cfg.provider = ChatProviderKind::Local;
        }
    } else if let Some(k) = req.get("api_key").and_then(Value::as_str) {
        let cleaned = clean_secret(k);
        if !cleaned.is_empty() {
            cfg.api_key = cleaned;
        }
    }
    if let Some(m) = req.get("model").and_then(Value::as_str) {
        cfg.model = normalize_model(cfg.provider, m);
    } else {
        cfg.model = normalize_model(cfg.provider, &cfg.model);
    }
    if let Some(u) = req.get("base_url").and_then(Value::as_str) {
        cfg.base_url = u.trim().to_string();
    }
    if let Some(acc) = req.get("risk_accepted").and_then(Value::as_bool) {
        cfg.risk_accepted = acc;
    }
    validate_config(&cfg)?;
    Ok(cfg)
}

#[derive(Debug, Clone)]
pub struct CloudReply {
    pub diagnosis: String,
    pub headline: String,
    pub takeaway: Option<String>,
    pub evidence: Vec<String>,
    pub actions: Vec<String>,
    pub follow_ups: Vec<String>,
}

/// Calls the configured third-party cloud provider with the user's privacy-scrubbed
/// `TwinDigest` dossier and full multi-turn conversation history.
pub fn query_cloud(
    cfg: &ChatProviderConfig,
    digest: &TwinDigest,
    question: &str,
    history: &[ChatTurn],
) -> Result<CloudReply, String> {
    if !cfg.is_cloud_ready() {
        return Err("cloud provider is not enabled or missing API key / risk consent".into());
    }
    let system_prompt = build_system_prompt(digest, history);
    let raw_text = match cfg.provider {
        ChatProviderKind::Local => return Err("local provider cannot run cloud query".into()),
        ChatProviderKind::Gemini => call_gemini(cfg, &system_prompt, history, question, true)?,
        ChatProviderKind::Claude => call_claude(cfg, &system_prompt, history, question)?,
        ChatProviderKind::OpenAI | ChatProviderKind::Custom => {
            call_openai_compat(cfg, &system_prompt, history, question)?
        }
    };
    Ok(parse_cloud_reply(&raw_text))
}

/// Quick live connectivity test against the configured provider (or a candidate config).
pub fn test_connection(cfg: &ChatProviderConfig) -> Result<String, String> {
    if !cfg.provider.is_cloud() {
        return Ok("Local SLM mode active — no external API key needed.".into());
    }
    if cfg.api_key.trim().is_empty() {
        return Err("Enter an API key first to test the connection.".into());
    }
    let sys = "Reply with a single short sentence confirming connectivity.";
    let text = match cfg.provider {
        ChatProviderKind::Local => unreachable!(),
        ChatProviderKind::Gemini => call_gemini(cfg, sys, &[], "Reply with: OK", false)?,
        ChatProviderKind::Claude => call_claude(cfg, sys, &[], "Reply with: OK")?,
        ChatProviderKind::OpenAI | ChatProviderKind::Custom => call_openai_compat(cfg, sys, &[], "Reply with: OK")?,
    };
    let preview: String = text.trim().chars().take(80).collect();
    Ok(format!("Connected to {} ({}) — {}", cfg.provider.display_name(), cfg.effective_model(), preview))
}

fn build_system_prompt(digest: &TwinDigest, history: &[ChatTurn]) -> String {
    let dossier = digest.llm_context_block();
    let user_index: Vec<String> = history
        .iter()
        .filter(|t| t.role == "user")
        .enumerate()
        .map(|(i, t)| format!("  Prompt #{}: \"{}\"", i + 1, t.content.replace('\n', " ")))
        .collect();
    let conv_index = if user_index.is_empty() {
        String::new()
    } else {
        format!(
            "\nPRIOR USER PROMPTS IN THIS CHAT (exact order):\n{}\n",
            user_index.join("\n")
        )
    };
    format!(
        "You are Atoshi's direct, attentive, non-bullshit personal behavioural analyst.\n\
         The user explicitly opted in to send their aggregated, privacy-scrubbed Twin summary below.\n\
         RULES:\n\
         1. Ground EVERY claim strictly in the TRACKED TWIN DATA below. Never invent, alter, or guess numbers.\n\
         2. Speak directly to the user ('you/your'). Be honest, insightful, concrete, and concise — zero corporate fluff.\n\
         3. Pay close attention to what the user actually said: if they follow up on a specific point (#1/#2), push back with a personal constraint, ask for a recap, or ask about an earlier prompt (e.g. 'what was my second prompt?'), answer THAT directly instead of repeating an old report.\n\
         4. Respond ONLY with a valid JSON object (no markdown outside JSON) with this exact shape:\n\
         {{\"diagnosis\":\"3-6 word sharp label\",\"headline\":\"direct 1-2 sentence answer citing exact numbers\",\"takeaway\":\"1 punchy synthesis sentence (or empty string if casual chat)\",\"evidence\":[\"short quantified fact 1\",\"fact 2\"],\"actions\":[\"concrete next move 1\",\"next move 2\"],\"follow_ups\":[\"short suggested follow-up question 1\",\"suggested follow-up 2\"]}}\n\n\
         TRACKED TWIN DATA:\n{dossier}{conv_index}"
    )
}

fn call_gemini(
    cfg: &ChatProviderConfig,
    system_prompt: &str,
    history: &[ChatTurn],
    question: &str,
    json_mode: bool,
) -> Result<String, String> {
    let body = build_gemini_body(system_prompt, history, question, json_mode);
    let model = cfg.effective_model();
    let base = cfg.effective_base_url();
    let custom_base = !cfg.base_url.trim().is_empty();
    let is_vertex_express_key = cfg.api_key.trim().starts_with("AQ.");

    let urls: Vec<String> = if custom_base {
        vec![format!("{base}/v1beta/models/{model}:generateContent")]
    } else if is_vertex_express_key {
        // Google Cloud / Vertex AI Express API keys (`AQ.Ab...`) work on aiplatform.googleapis.com
        // (and fall back cleanly to generativelanguage.googleapis.com if routed via AI Studio).
        vec![
            format!("https://aiplatform.googleapis.com/v1/publishers/google/models/{model}:generateContent"),
            format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"),
        ]
    } else {
        vec![
            format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"),
            format!("https://aiplatform.googleapis.com/v1/publishers/google/models/{model}:generateContent"),
        ]
    };

    let mut last_err = String::new();
    for url in urls {
        let headers = vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("x-goog-api-key".to_string(), cfg.api_key.trim().to_string()),
        ];
        match curl_post_json(&url, &headers, &body) {
            Ok(resp) => {
                if let Some(err) = resp.get("error") {
                    let msg = err.get("message").and_then(Value::as_str).unwrap_or("Gemini API error");
                    last_err = format!("Gemini error: {msg}");
                    continue;
                }
                if let Some(text) = extract_gemini_text(&resp) {
                    return Ok(text);
                }
                last_err = "Gemini returned no candidate text".into();
            }
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn build_gemini_body(system_prompt: &str, history: &[ChatTurn], question: &str, json_mode: bool) -> Value {
    let mut contents: Vec<Value> = history
        .iter()
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|turn| {
            let role = if turn.role == "assistant" || turn.role == "model" { "model" } else { "user" };
            json!({ "role": role, "parts": [{ "text": turn.content }] })
        })
        .collect();
    contents.push(json!({ "role": "user", "parts": [{ "text": question }] }));
    let mut gen_cfg = json!({
        "temperature": 0.2,
        "maxOutputTokens": if json_mode { 2048 } else { 256 },
        "thinkingConfig": { "thinkingBudget": 0 }
    });
    if json_mode {
        gen_cfg["responseMimeType"] = json!("application/json");
    }
    json!({
        "systemInstruction": { "parts": [{ "text": system_prompt }] },
        "contents": contents,
        "generationConfig": gen_cfg,
    })
}

fn extract_gemini_text(resp: &Value) -> Option<String> {
    let parts = resp.pointer("/candidates/0/content/parts")?.as_array()?;
    let joined: Vec<&str> = parts
        .iter()
        .filter(|p| !p.get("thought").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect();
    let out = joined.join("\n").trim().to_string();
    (!out.is_empty()).then_some(out)
}

fn call_claude(
    cfg: &ChatProviderConfig,
    system_prompt: &str,
    history: &[ChatTurn],
    question: &str,
) -> Result<String, String> {
    let url = format!("{}/v1/messages", cfg.effective_base_url());
    let body = build_claude_body(&cfg.effective_model(), system_prompt, history, question);
    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("x-api-key".to_string(), cfg.api_key.trim().to_string()),
        ("anthropic-version".to_string(), "2023-06-01".to_string()),
    ];
    let resp = curl_post_json(&url, &headers, &body)?;
    if let Some(err) = resp.get("error") {
        let msg = err.get("message").and_then(Value::as_str).unwrap_or("Anthropic API error");
        return Err(format!("Claude error: {msg}"));
    }
    let blocks = resp
        .get("content")
        .and_then(Value::as_array)
        .ok_or("Claude response missing content array")?;
    let text: Vec<&str> = blocks.iter().filter_map(|b| b.get("text").and_then(Value::as_str)).collect();
    let joined = text.join("\n").trim().to_string();
    if joined.is_empty() {
        Err("Claude returned empty response".into())
    } else {
        Ok(joined)
    }
}

fn build_claude_body(model: &str, system_prompt: &str, history: &[ChatTurn], question: &str) -> Value {
    let mut messages: Vec<Value> = history
        .iter()
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|turn| {
            let role = if turn.role == "assistant" { "assistant" } else { "user" };
            json!({ "role": role, "content": turn.content })
        })
        .collect();
    messages.push(json!({ "role": "user", "content": question }));
    json!({
        "model": model,
        "max_tokens": 900,
        "temperature": 0.2,
        "system": system_prompt,
        "messages": messages,
    })
}

fn call_openai_compat(
    cfg: &ChatProviderConfig,
    system_prompt: &str,
    history: &[ChatTurn],
    question: &str,
) -> Result<String, String> {
    let base = cfg.effective_base_url();
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let body = build_openai_body(&cfg.effective_model(), system_prompt, history, question);
    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Authorization".to_string(), format!("Bearer {}", cfg.api_key.trim())),
    ];
    let resp = curl_post_json(&url, &headers, &body)?;
    if let Some(err) = resp.get("error") {
        let msg = err.get("message").and_then(Value::as_str).unwrap_or("OpenAI API error");
        return Err(format!("OpenAI/API error: {msg}"));
    }
    resp.pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "API returned empty choices[0].message.content".into())
}

fn build_openai_body(model: &str, system_prompt: &str, history: &[ChatTurn], question: &str) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": system_prompt })];
    for turn in history.iter().rev().take(20).collect::<Vec<_>>().into_iter().rev() {
        let role = if turn.role == "assistant" { "assistant" } else { "user" };
        messages.push(json!({ "role": role, "content": turn.content }));
    }
    messages.push(json!({ "role": "user", "content": question }));
    json!({
        "model": model,
        "temperature": 0.2,
        "max_tokens": 900,
        "messages": messages,
    })
}

fn curl_post_json(url: &str, headers: &[(String, String)], body: &Value) -> Result<Value, String> {
    let body_str = body.to_string();
    let mut cfg = format!("url = \"{}\"\nrequest = \"POST\"\n", escape_curl(url));
    for (k, v) in headers {
        cfg.push_str(&format!("header = \"{}: {}\"\n", escape_curl(k), escape_curl(v)));
    }
    cfg.push_str(&format!("data-raw = \"{}\"\n", escape_curl(&body_str)));

    let mut child = Command::new("/usr/bin/curl")
        .args(["-sS", "--max-time", "25", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to run curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(cfg.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("HTTP request failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    serde_json::from_slice::<Value>(&out.stdout).map_err(|e| {
        let preview: String = String::from_utf8_lossy(&out.stdout).chars().take(180).collect();
        format!("invalid JSON from provider ({e}): {}", preview.trim())
    })
}

fn escape_curl(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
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

/// Parses structured JSON from the cloud model (stripping markdown fences if present),
/// falling back cleanly to plain prose so responses never fail on formatting.
pub fn parse_cloud_reply(raw: &str) -> CloudReply {
    let cleaned = strip_json_fence(raw.trim());
    if let Ok(v) = serde_json::from_str::<Value>(&cleaned)
        && v.is_object()
    {
        let str_list = |key: &str| -> Vec<String> {
            v.get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        };
        let headline = v
            .get("headline")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| cleaned.chars().take(360).collect());
        return CloudReply {
            diagnosis: v
                .get("diagnosis")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Cloud Twin Analysis".into()),
            headline,
            takeaway: v
                .get("takeaway")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            evidence: str_list("evidence"),
            actions: str_list("actions"),
            follow_ups: str_list("follow_ups"),
        };
    }

    CloudReply {
        diagnosis: "Cloud Twin Analysis".into(),
        headline: raw.trim().to_string(),
        takeaway: None,
        evidence: Vec::new(),
        actions: Vec::new(),
        follow_ups: Vec::new(),
    }
}

fn strip_json_fence(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map(|i| &rest[i + 1..]).unwrap_or(rest);
        if let Some(end) = after_lang.rfind("```") {
            return after_lang[..end].trim().to_string();
        }
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && end > start
    {
        return trimmed[start..=end].to_string();
    }
    trimmed.to_string()
}

/// CLI helper: `atoshi provider [status | local | set <gemini|claude|openai|custom> --key <k> [--model <m>] [--url <u>] --accept-risk | test | clear]`
pub fn provider_cmd(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: atoshi provider [status | local | set <gemini|claude|openai|custom> --key <api-key> [--model <name>] [--url <base-url>] --accept-risk | test | clear]";
    match args.first().map(String::as_str) {
        None | Some("status") => {
            let cfg = load_config();
            println!("Chat Provider     {}", cfg.provider.display_name());
            println!("Model             {}", cfg.effective_model());
            println!(
                "API Key           {}",
                if cfg.api_key.is_empty() { "none".into() } else { mask_api_key(&cfg.api_key) }
            );
            println!("Risk Accepted     {}", if cfg.risk_accepted { "yes" } else { "no" });
            println!("Active Mode       {}", if cfg.is_cloud_ready() { "Cloud (BYOK · At Your Own Risk)" } else { "Local SLM (100% On-Device)" });
            ExitCode::SUCCESS
        }
        Some("local") => {
            let mut cfg = load_config();
            cfg.provider = ChatProviderKind::Local;
            match save_config(&cfg) {
                Ok(()) => {
                    println!("Switched Ask Twin back to Local SLM (100% private & on-device).");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("atoshi provider: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("clear") => match save_config(&ChatProviderConfig::default()) {
            Ok(()) => {
                println!("Cleared saved API key and restored Local SLM.");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("atoshi provider: {e}");
                ExitCode::FAILURE
            }
        },
        Some("test") => {
            let cfg = load_config();
            match test_connection(&cfg) {
                Ok(msg) => {
                    println!("{msg}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("atoshi provider test failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("set") => {
            let Some(kind_str) = args.get(1).map(String::as_str) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            let kind = match ChatProviderKind::parse(kind_str) {
                Ok(k) => k,
                Err(e) => {
                    eprintln!("atoshi provider: {e}");
                    return ExitCode::from(2);
                }
            };
            let mut cfg = load_config();
            cfg.provider = kind;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--key" if i + 1 < args.len() => {
                        cfg.api_key = clean_secret(&args[i + 1]);
                        i += 2;
                    }
                    "--model" if i + 1 < args.len() => {
                        cfg.model = normalize_model(cfg.provider, &args[i + 1]);
                        i += 2;
                    }
                    "--url" if i + 1 < args.len() => {
                        cfg.base_url = args[i + 1].trim().to_string();
                        i += 2;
                    }
                    "--accept-risk" => {
                        cfg.risk_accepted = true;
                        i += 1;
                    }
                    other => {
                        eprintln!("atoshi provider: unknown flag `{other}`\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            match save_config(&cfg) {
                Ok(()) => {
                    println!(
                        "Configured {} ({}, key {}) — active at your own privacy risk.",
                        cfg.provider.display_name(),
                        cfg.effective_model(),
                        mask_api_key(&cfg.api_key)
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("atoshi provider: {e}");
                    ExitCode::from(2)
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_key_hides_middle_and_never_leaks_full_secret() {
        let masked = mask_api_key("AQ.FAKE0000000000000000000000000000000000000TEST");
        assert_eq!(masked, "AQ.F…TEST");
        assert!(!masked.contains("000000"));
        assert_eq!(mask_api_key("short"), "••••••••");
        assert_eq!(mask_api_key(""), "");
    }

    #[test]
    fn safe_ui_json_never_exposes_raw_api_key() {
        let cfg = ChatProviderConfig {
            provider: ChatProviderKind::Claude,
            api_key: "sk-ant-secret-key-99887766".into(),
            model: "claude-sonnet-4-5".into(),
            base_url: String::new(),
            risk_accepted: true,
        };
        let ui = cfg.safe_ui_json("Offline · Distil SLM").to_string();
        assert!(!ui.contains("sk-ant-secret-key-99887766"));
        assert!(ui.contains("sk-a…7766"));
        assert!(ui.contains("Anthropic Claude"));
    }

    #[test]
    fn parse_cloud_reply_handles_fenced_json_and_plain_text_fallback() {
        let fenced = "```json\n{\"diagnosis\":\"Night Drift\",\"headline\":\"You lose 4% on x.com.\",\"takeaway\":\"Lock x.com at night.\",\"evidence\":[\"x.com 3m 03s\"],\"actions\":[\"Block x.com\"],\"follow_ups\":[\"Why at night?\"]}\n```";
        let parsed = parse_cloud_reply(fenced);
        assert_eq!(parsed.diagnosis, "Night Drift");
        assert_eq!(parsed.headline, "You lose 4% on x.com.");
        assert_eq!(parsed.takeaway.as_deref(), Some("Lock x.com at night."));
        assert_eq!(parsed.evidence, vec!["x.com 3m 03s"]);
        assert_eq!(parsed.actions, vec!["Block x.com"]);
        assert_eq!(parsed.follow_ups, vec!["Why at night?"]);

        let plain = parse_cloud_reply("Plain answer without JSON.");
        assert_eq!(plain.headline, "Plain answer without JSON.");
        assert!(plain.evidence.is_empty());
    }

    #[test]
    fn builds_multi_turn_payloads_for_gemini_claude_and_openai() {
        let history = vec![
            ChatTurn { role: "user".into(), content: "Where do I waste time?".into(), ..ChatTurn::default() },
            ChatTurn {
                role: "assistant".into(),
                content: "You lose 3m on x.com.".into(),
                lens: Some("Time-Leak Audit".into()),
                ..ChatTurn::default()
            },
        ];
        let g = build_gemini_body("SYS", &history, "How do I fix that?", true);
        assert_eq!(g["contents"].as_array().unwrap().len(), 3);
        assert_eq!(g["contents"][1]["role"], "model");
        assert_eq!(g["generationConfig"]["responseMimeType"], "application/json");

        let c = build_claude_body("claude-sonnet-4-5", "SYS", &history, "How do I fix that?");
        assert_eq!(c["messages"].as_array().unwrap().len(), 3);
        assert_eq!(c["system"], "SYS");

        let o = build_openai_body("gpt-4o-mini", "SYS", &history, "How do I fix that?");
        assert_eq!(o["messages"].as_array().unwrap().len(), 4);
        assert_eq!(o["messages"][0]["role"], "system");
    }

    #[test]
    fn normalizes_auto_capitalized_and_prefixed_model_names() {
        assert_eq!(normalize_model(ChatProviderKind::Gemini, "Gemini-3.8-flash"), "gemini-3.8-flash");
        assert_eq!(normalize_model(ChatProviderKind::Gemini, " models/Gemini-3.8-Flash "), "gemini-3.8-flash");
        assert_eq!(
            normalize_model(ChatProviderKind::Gemini, "publishers/google/models/gemini-3.8-flash"),
            "gemini-3.8-flash"
        );
        assert_eq!(normalize_model(ChatProviderKind::Claude, " Claude-Sonnet-4-5 "), "claude-sonnet-4-5");
        assert_eq!(normalize_model(ChatProviderKind::Custom, "Meta-Llama/Llama-3.3"), "Meta-Llama/Llama-3.3");
        assert_eq!(clean_secret("  \"AQ.test\nkey\"  "), "AQ.testkey");
    }
}
