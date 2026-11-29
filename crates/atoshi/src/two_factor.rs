//! Privacy Lock (SMS Two-Factor Authentication via Vonage Messages / SMS API).
//!
//! Protects two sensitive boundaries in Atoshi:
//! 1. Enrolling or changing the user's recovery phone number in Settings (verified via SMS OTP
//!    before saving; once saved, displayed as bullet dots with only the last 3 digits plain).
//! 2. Switching Ask Twin from the private on-device Local SLM to an External Analyst
//!    (Gemini, Claude, ChatGPT, or Custom API): requires an enrolled phone number and a
//!    freshly verified SMS OTP before activating cloud mode.
//!
//! Security & privacy invariants:
//! - Phone number & Vonage credentials are stored atomically (`0600`) in
//!   `<data_dir>/two_factor.json` and NEVER echoed raw to HTML/JS.
//! - Credentials are passed to `/usr/bin/curl --config -` over stdin so secrets never
//!   appear in process listings (`ps`).
//! - OTP codes are generated from `atoshi_core::store::random_bytes`, live strictly in
//!   memory (5-minute TTL, max 5 attempts), and are verified in constant time.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use atoshi_core::store::random_bytes;
use serde_json::{Value, json};

use crate::paths;

const OTP_TTL: Duration = Duration::from_secs(5 * 60);
const TOKEN_TTL: Duration = Duration::from_secs(3 * 60);
const MAX_OTP_ATTEMPTS: u8 = 5;
const DEFAULT_SENDER_ID: &str = "Atoshi";
const MESSAGES_API_URL: &str = "https://api.nexmo.com/v1/messages";
const LEGACY_SMS_API_URL: &str = "https://rest.nexmo.com/sms/json";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TwoFactorConfig {
    /// Verified recipient number stored as E.164 digits without leading `+` (e.g. `491701234567`).
    pub phone_digits: String,
    pub vonage_api_key: String,
    pub vonage_api_secret: String,
    pub vonage_from: String,
}

impl TwoFactorConfig {
    pub fn is_enrolled(&self) -> bool {
        !self.phone_digits.is_empty()
    }

    pub fn effective_api_key(&self) -> String {
        if !self.vonage_api_key.trim().is_empty() {
            self.vonage_api_key.trim().to_string()
        } else {
            clean_secret(&std::env::var("VONAGE_API_KEY").unwrap_or_default())
        }
    }

    pub fn effective_api_secret(&self) -> String {
        if !self.vonage_api_secret.trim().is_empty() {
            self.vonage_api_secret.trim().to_string()
        } else {
            clean_secret(&std::env::var("VONAGE_API_SECRET").unwrap_or_default())
        }
    }

    pub fn effective_from(&self) -> String {
        let configured = self.vonage_from.trim();
        if !configured.is_empty() {
            configured.to_string()
        } else {
            let env_from = std::env::var("VONAGE_FROM").unwrap_or_default();
            let trimmed = env_from.trim();
            if trimmed.is_empty() {
                DEFAULT_SENDER_ID.to_string()
            } else {
                trimmed.to_string()
            }
        }
    }

    pub fn masked_phone(&self) -> String {
        mask_phone(&self.phone_digits)
    }

    /// Sanitized JSON exposed to the Dashboard UI (`window.ATOSHI.two_factor`).
    /// NEVER contains the raw phone number or Vonage API secret.
    pub fn safe_ui_json(&self) -> Value {
        let key = self.effective_api_key();
        let secret = self.effective_api_secret();
        json!({
            "enrolled": self.is_enrolled(),
            "phone_masked": self.masked_phone(),
            "has_vonage_creds": !key.is_empty() && !secret.is_empty(),
            "has_api_key": !key.is_empty(),
            "has_api_secret": !secret.is_empty(),
            "api_key_hint": mask_short_secret(&key),
            "api_secret_hint": mask_short_secret(&secret),
            "vonage_from": self.effective_from(),
            "from_env": self.vonage_api_key.trim().is_empty() && !key.is_empty(),
        })
    }

    fn to_disk_json(&self) -> Value {
        json!({
            "phone_digits": self.phone_digits,
            "vonage_api_key": self.vonage_api_key,
            "vonage_api_secret": self.vonage_api_secret,
            "vonage_from": self.vonage_from,
        })
    }

    fn from_disk_json(v: &Value) -> Self {
        let raw_phone = v.get("phone_digits").and_then(Value::as_str).unwrap_or_default();
        let phone_digits = normalize_phone(raw_phone).unwrap_or_default();
        Self {
            phone_digits,
            vonage_api_key: clean_secret(v.get("vonage_api_key").and_then(Value::as_str).unwrap_or_default()),
            vonage_api_secret: clean_secret(v.get("vonage_api_secret").and_then(Value::as_str).unwrap_or_default()),
            vonage_from: v.get("vonage_from").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChallengePurpose {
    EnrollPhone(String),
    SwitchToCloud,
}

#[derive(Debug, Clone)]
struct PendingChallenge {
    code: String,
    purpose: ChallengePurpose,
    expires_at: Instant,
    attempts: u8,
}

#[derive(Debug, Clone)]
struct IssuedToken {
    expires_at: Instant,
}

#[derive(Default)]
struct TwoFactorState {
    challenges: HashMap<String, PendingChallenge>,
    switch_tokens: HashMap<String, IssuedToken>,
}

static STATE: OnceLock<Mutex<TwoFactorState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<TwoFactorState> {
    STATE.get_or_init(|| Mutex::new(TwoFactorState::default()))
}

fn config_path() -> PathBuf {
    paths::data_dir().join("two_factor.json")
}

pub fn load_config() -> TwoFactorConfig {
    let Ok(bytes) = std::fs::read(config_path()) else {
        return TwoFactorConfig::default();
    };
    serde_json::from_slice::<Value>(&bytes)
        .map(|v| TwoFactorConfig::from_disk_json(&v))
        .unwrap_or_default()
}

pub fn save_config(cfg: &TwoFactorConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create data dir: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut bytes = serde_json::to_vec_pretty(&cfg.to_disk_json()).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    std::fs::write(&tmp, &bytes).map_err(|e| format!("write two_factor config: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &path).map_err(|e| format!("save two_factor config: {e}"))
}

/// Normalizes a user-entered phone number to E.164 digits without leading `+`
/// (Vonage Messages & SMS APIs expect country code + national number, e.g. `491701234567`).
pub fn normalize_phone(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a phone number with country code (for example +49 170 1234567).".into());
    }
    let mut digits = String::with_capacity(trimmed.len());
    for (idx, ch) in trimmed.chars().enumerate() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if matches!(ch, ' ' | '-' | '(' | ')' | '.') || (ch == '+' && idx == 0) {
            continue;
        } else {
            return Err("Phone number may contain only digits, spaces, hyphens, parentheses, and a leading +.".into());
        }
    }
    // Strip international `00` prefix if the user typed e.g. `0049...` instead of `+49...`.
    if let Some(stripped) = digits.strip_prefix("00") {
        digits = stripped.to_string();
    }
    if digits.len() < 7 || digits.len() > 15 {
        return Err(
            "Enter a valid international phone number with country code (7 to 15 digits, e.g. +49 170 1234567).".into(),
        );
    }
    if digits.starts_with('0') {
        return Err("Include your country code without a leading 0 (for example +49… instead of 0170…).".into());
    }
    Ok(digits)
}

/// Hides all digits of the saved phone number as bullet dots (`•`), keeping ONLY the last 3 digits plain.
/// Example: `491701234567` -> `•••••••••567`.
pub fn mask_phone(phone_digits: &str) -> String {
    let digits: Vec<char> = phone_digits.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return String::new();
    }
    if digits.len() <= 3 {
        let plain: String = digits.iter().collect();
        return format!("•••{plain}");
    }
    let hidden_len = digits.len() - 3;
    let mut out = String::with_capacity(hidden_len * 3 + 3);
    for _ in 0..hidden_len {
        out.push('•');
    }
    for &d in &digits[hidden_len..] {
        out.push(d);
    }
    out
}

fn mask_short_secret(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        return "••••".to_string();
    }
    let tail: String = chars[chars.len() - 3..].iter().collect();
    let dots = "•".repeat(chars.len().saturating_sub(3).min(8));
    format!("{dots}{tail}")
}

fn clean_secret(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn generate_otp_code() -> Result<String, String> {
    let bytes = random_bytes::<4>().map_err(|e| format!("random otp: {e}"))?;
    let val = u32::from_be_bytes(bytes) % 1_000_000;
    Ok(format!("{val:06}"))
}

fn generate_id() -> Result<String, String> {
    let bytes = random_bytes::<16>().map_err(|e| format!("random id: {e}"))?;
    let mut out = String::with_capacity(32);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Saves or updates Vonage API credentials (`api_key`, `api_secret`, optional `from` sender ID).
pub fn update_vonage_credentials(req: &Value) -> Result<TwoFactorConfig, String> {
    let mut cfg = load_config();
    if let Some(k) = req.get("api_key").and_then(Value::as_str) {
        let cleaned = clean_secret(k);
        if !cleaned.is_empty() {
            cfg.vonage_api_key = cleaned;
        }
    }
    if let Some(s) = req.get("api_secret").and_then(Value::as_str) {
        let cleaned = clean_secret(s);
        if !cleaned.is_empty() {
            cfg.vonage_api_secret = cleaned;
        }
    }
    if let Some(f) = req.get("vonage_from").and_then(Value::as_str) {
        cfg.vonage_from = f.trim().to_string();
    }
    if cfg.effective_api_key().is_empty() || cfg.effective_api_secret().is_empty() {
        return Err("Enter both your Vonage API Key (8 characters) and Vonage API Secret.".into());
    }
    save_config(&cfg)?;
    Ok(cfg)
}

/// Removes the enrolled phone number while preserving Vonage API credentials.
pub fn remove_phone() -> Result<TwoFactorConfig, String> {
    let mut cfg = load_config();
    cfg.phone_digits.clear();
    save_config(&cfg)?;
    if let Ok(mut st) = state_lock().lock() {
        st.challenges.clear();
        st.switch_tokens.clear();
    }
    Ok(cfg)
}

/// Starts Step 1 (Settings phone enrollment): validates phone, sends a 6-digit SMS via Vonage,
/// and returns `(challenge_id, masked_phone)`.
pub fn start_enroll(raw_phone: &str, inline_creds: Option<&Value>) -> Result<(String, String), String> {
    let phone_digits = normalize_phone(raw_phone)?;
    let mut cfg = load_config();
    if let Some(req) = inline_creds {
        let mut changed = false;
        if let Some(k) = req.get("api_key").and_then(Value::as_str) {
            let cleaned = clean_secret(k);
            if !cleaned.is_empty() {
                cfg.vonage_api_key = cleaned;
                changed = true;
            }
        }
        if let Some(s) = req.get("api_secret").and_then(Value::as_str) {
            let cleaned = clean_secret(s);
            if !cleaned.is_empty() {
                cfg.vonage_api_secret = cleaned;
                changed = true;
            }
        }
        if let Some(f) = req.get("vonage_from").and_then(Value::as_str) {
            let trimmed = f.trim();
            if !trimmed.is_empty() && trimmed != cfg.vonage_from {
                cfg.vonage_from = trimmed.to_string();
                changed = true;
            }
        }
        if changed {
            save_config(&cfg)?;
        }
    }
    let code = generate_otp_code()?;
    let sms_text = format!("Atoshi 2FA: Your verification code to save this phone number is {code}. Expires in 5 min.");
    send_vonage_sms(&cfg, &phone_digits, &sms_text)?;
    let challenge_id = register_challenge(code, ChallengePurpose::EnrollPhone(phone_digits.clone()))?;
    Ok((challenge_id, mask_phone(&phone_digits)))
}

/// Verifies the 6-digit SMS OTP for phone enrollment and persists the verified phone number.
pub fn verify_enroll(challenge_id: &str, code: &str) -> Result<TwoFactorConfig, String> {
    let purpose = verify_challenge(challenge_id, code)?;
    let ChallengePurpose::EnrollPhone(phone_digits) = purpose else {
        return Err("Verification challenge does not match phone enrollment.".into());
    };
    let mut cfg = load_config();
    cfg.phone_digits = phone_digits;
    save_config(&cfg)?;
    Ok(cfg)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchStartError {
    PhoneRequired,
    Failed(String),
}

/// Starts Step 2 (switching Local SLM -> Cloud provider): requires an enrolled phone number,
/// dispatches a 6-digit SMS confirmation code via Vonage, and returns `(challenge_id, masked_phone)`.
pub fn start_cloud_switch(provider_label: &str) -> Result<(String, String), SwitchStartError> {
    let cfg = load_config();
    if !cfg.is_enrolled() {
        return Err(SwitchStartError::PhoneRequired);
    }
    let code = generate_otp_code().map_err(SwitchStartError::Failed)?;
    let label = if provider_label.trim().is_empty() {
        "a cloud AI provider"
    } else {
        provider_label.trim()
    };
    let sms_text = format!(
        "Atoshi 2FA: Your code to switch from Local SLM to {label} is {code}. Expires in 5 min."
    );
    send_vonage_sms(&cfg, &cfg.phone_digits, &sms_text).map_err(SwitchStartError::Failed)?;
    let challenge_id = register_challenge(code, ChallengePurpose::SwitchToCloud).map_err(SwitchStartError::Failed)?;
    Ok((challenge_id, cfg.masked_phone()))
}

/// Verifies the 6-digit SMS OTP for switching to Cloud AI and issues a single-use `verification_token`.
pub fn verify_cloud_switch(challenge_id: &str, code: &str) -> Result<String, String> {
    let purpose = verify_challenge(challenge_id, code)?;
    if purpose != ChallengePurpose::SwitchToCloud {
        return Err("Verification challenge does not match cloud provider switch.".into());
    }
    issue_switch_token()
}

/// Consumes a single-use `verification_token` when `POST /api/provider` activates a cloud provider.
pub fn consume_switch_token(token: &str) -> bool {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Ok(mut st) = state_lock().lock() else {
        return false;
    };
    let now = Instant::now();
    st.switch_tokens.retain(|_, entry| entry.expires_at > now);
    st.switch_tokens.remove(trimmed).is_some()
}

fn register_challenge(code: String, purpose: ChallengePurpose) -> Result<String, String> {
    let id = generate_id()?;
    let mut st = state_lock().lock().map_err(|_| "2FA state lock poisoned".to_string())?;
    let now = Instant::now();
    st.challenges.retain(|_, ch| ch.expires_at > now);
    st.challenges.insert(
        id.clone(),
        PendingChallenge {
            code,
            purpose,
            expires_at: now + OTP_TTL,
            attempts: 0,
        },
    );
    Ok(id)
}

fn verify_challenge(challenge_id: &str, raw_code: &str) -> Result<ChallengePurpose, String> {
    let id = challenge_id.trim();
    if id.is_empty() {
        return Err("Missing 2FA challenge ID — click Send SMS code first.".into());
    }
    let code: String = raw_code.chars().filter(|c| c.is_ascii_digit()).collect();
    if code.len() != 6 {
        return Err("Enter the 6-digit verification code from your SMS.".into());
    }
    let mut st = state_lock().lock().map_err(|_| "2FA state lock poisoned".to_string())?;
    let now = Instant::now();
    st.challenges.retain(|_, ch| ch.expires_at > now);

    let Some(entry) = st.challenges.get_mut(id) else {
        return Err("Verification code expired or not found. Request a new SMS code.".into());
    };
    if constant_time_eq(code.as_bytes(), entry.code.as_bytes()) {
        let purpose = entry.purpose.clone();
        st.challenges.remove(id);
        return Ok(purpose);
    }
    entry.attempts = entry.attempts.saturating_add(1);
    let left = MAX_OTP_ATTEMPTS.saturating_sub(entry.attempts);
    if left == 0 {
        st.challenges.remove(id);
        return Err("Too many incorrect attempts. Please request a new SMS code.".into());
    }
    Err(format!(
        "Incorrect 6-digit code ({left} attempt{} remaining).",
        if left == 1 { "" } else { "s" }
    ))
}

fn issue_switch_token() -> Result<String, String> {
    let token = generate_id()?;
    let mut st = state_lock().lock().map_err(|_| "2FA state lock poisoned".to_string())?;
    let now = Instant::now();
    st.switch_tokens.retain(|_, entry| entry.expires_at > now);
    st.switch_tokens.insert(token.clone(), IssuedToken { expires_at: now + TOKEN_TTL });
    Ok(token)
}

/// Dispatches an SMS via Vonage **Messages API** (`POST https://api.nexmo.com/v1/messages` with
/// HTTP Basic Auth `api_key:api_secret`), automatically falling back to Vonage **SMS API**
/// (`POST https://rest.nexmo.com/sms/json`) if the Messages API endpoint rejects the account.
fn send_vonage_sms(cfg: &TwoFactorConfig, to_digits: &str, text: &str) -> Result<String, String> {
    let api_key = cfg.effective_api_key();
    let api_secret = cfg.effective_api_secret();
    if api_key.is_empty() || api_secret.is_empty() {
        return Err(
            "Configure your Vonage API Key (8 characters) and Vonage API Secret in Settings → 2FA Privacy Lock first."
                .into(),
        );
    }
    let from = cfg.effective_from();
    match send_via_messages_api(&api_key, &api_secret, &from, to_digits, text) {
        Ok(uuid) => Ok(uuid),
        Err(messages_err) => {
            // Fall back to Vonage legacy SMS API (some accounts / trial credits default to SMS API).
            match send_via_legacy_sms_api(&api_key, &api_secret, &from, to_digits, text) {
                Ok(msg_id) => Ok(msg_id),
                Err(sms_err) => Err(format!(
                    "Vonage SMS delivery failed. Messages API: {messages_err} · SMS API: {sms_err}"
                )),
            }
        }
    }
}

fn build_messages_api_payload(from: &str, to_digits: &str, text: &str) -> Value {
    json!({
        "channel": "sms",
        "message_type": "text",
        "to": to_digits,
        "from": from,
        "text": text,
    })
}

fn build_legacy_sms_payload(api_key: &str, api_secret: &str, from: &str, to_digits: &str, text: &str) -> Value {
    json!({
        "api_key": api_key,
        "api_secret": api_secret,
        "to": to_digits,
        "from": from,
        "text": text,
    })
}

fn send_via_messages_api(
    api_key: &str,
    api_secret: &str,
    from: &str,
    to_digits: &str,
    text: &str,
) -> Result<String, String> {
    let body = build_messages_api_payload(from, to_digits, text);
    let basic = format!("{api_key}:{api_secret}");
    let (status, resp) = curl_post_json(MESSAGES_API_URL, Some(&basic), &body)?;
    if (200..300).contains(&status) {
        let uuid = resp
            .get("message_uuid")
            .and_then(Value::as_str)
            .unwrap_or("sent")
            .to_string();
        return Ok(uuid);
    }
    let detail = resp
        .get("detail")
        .and_then(Value::as_str)
        .or_else(|| resp.get("title").and_then(Value::as_str))
        .unwrap_or("request rejected");
    Err(format!("HTTP {status} — {detail}"))
}

fn send_via_legacy_sms_api(
    api_key: &str,
    api_secret: &str,
    from: &str,
    to_digits: &str,
    text: &str,
) -> Result<String, String> {
    let body = build_legacy_sms_payload(api_key, api_secret, from, to_digits, text);
    let (status, resp) = curl_post_json(LEGACY_SMS_API_URL, None, &body)?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    if let Some(first) = resp.pointer("/messages/0") {
        let code = first.get("status").and_then(Value::as_str).unwrap_or("");
        if code == "0" {
            let id = first
                .get("message-id")
                .and_then(Value::as_str)
                .unwrap_or("sent")
                .to_string();
            return Ok(id);
        }
        let err_text = first
            .get("error-text")
            .and_then(Value::as_str)
            .unwrap_or("unknown Vonage SMS error");
        return Err(format!("status {code} — {err_text}"));
    }
    Err("unexpected response from Vonage SMS API".into())
}

fn curl_post_json(url: &str, basic_auth: Option<&str>, body: &Value) -> Result<(u16, Value), String> {
    let body_str = body.to_string();
    let mut cfg = format!(
        "url = \"{}\"\nrequest = \"POST\"\nheader = \"Content-Type: application/json\"\nheader = \"Accept: application/json\"\n",
        escape_curl(url)
    );
    if let Some(user_pass) = basic_auth {
        cfg.push_str(&format!("user = \"{}\"\n", escape_curl(user_pass)));
    }
    cfg.push_str(&format!("data-raw = \"{}\"\n", escape_curl(&body_str)));
    cfg.push_str("write-out = \"\\n%{http_code}\"\n");

    let mut child = Command::new("/usr/bin/curl")
        .args(["-sS", "--max-time", "20", "--config", "-"])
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
        return Err(format!(
            "HTTP request failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (raw_body, code_str) = stdout.rsplit_once('\n').unwrap_or(("", stdout.trim()));
    let status = code_str.trim().parse::<u16>().unwrap_or(0);
    let parsed = serde_json::from_str::<Value>(raw_body.trim()).unwrap_or_else(|_| {
        json!({ "detail": raw_body.trim().chars().take(180).collect::<String>() })
    });
    Ok((status, parsed))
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

/// CLI helper: `atoshi 2fa [status | vonage --key <k> --secret <s> [--from <id>] | remove]`
pub fn two_factor_cmd(args: &[String]) -> ExitCode {
    const USAGE: &str =
        "usage: atoshi 2fa [status | vonage --key <api-key> --secret <api-secret> [--from <sender>] | remove]";
    match args.first().map(String::as_str) {
        None | Some("status") => {
            let cfg = load_config();
            println!(
                "Phone Number      {}",
                if cfg.is_enrolled() { cfg.masked_phone() } else { "not set".into() }
            );
            println!(
                "Vonage API Key    {}",
                if cfg.effective_api_key().is_empty() {
                    "not set".into()
                } else {
                    mask_short_secret(&cfg.effective_api_key())
                }
            );
            println!(
                "Vonage API Secret {}",
                if cfg.effective_api_secret().is_empty() {
                    "not set".into()
                } else {
                    mask_short_secret(&cfg.effective_api_secret())
                }
            );
            println!("SMS Sender ID     {}", cfg.effective_from());
            ExitCode::SUCCESS
        }
        Some("vonage") => {
            let mut api_key = String::new();
            let mut api_secret = String::new();
            let mut from = String::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--key" | "-k" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("{USAGE}");
                            return ExitCode::from(2);
                        };
                        api_key = v.clone();
                        i += 2;
                    }
                    "--secret" | "-s" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("{USAGE}");
                            return ExitCode::from(2);
                        };
                        api_secret = v.clone();
                        i += 2;
                    }
                    "--from" | "-f" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("{USAGE}");
                            return ExitCode::from(2);
                        };
                        from = v.clone();
                        i += 2;
                    }
                    other => {
                        eprintln!("atoshi 2fa: unknown argument `{other}`\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            let req = json!({
                "api_key": api_key,
                "api_secret": api_secret,
                "vonage_from": from,
            });
            match update_vonage_credentials(&req) {
                Ok(cfg) => {
                    println!(
                        "Saved Vonage credentials (key {}, sender {}).",
                        mask_short_secret(&cfg.effective_api_key()),
                        cfg.effective_from()
                    );
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("atoshi 2fa: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("remove") => match remove_phone() {
            Ok(_) => {
                println!("Removed saved 2FA phone number.");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("atoshi 2fa: {err}");
                ExitCode::FAILURE
            }
        },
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
    fn mask_phone_hides_digits_as_dots_and_keeps_last_three_plain() {
        assert_eq!(mask_phone("491701234567"), "•••••••••567");
        assert_eq!(mask_phone("+49 170 123 4567"), "•••••••••567");
        assert_eq!(mask_phone("12025550199"), "••••••••199");
        assert_eq!(mask_phone(""), "");
        assert_eq!(mask_phone("123"), "•••123");
    }

    #[test]
    fn normalize_phone_accepts_international_formats_and_rejects_invalid() {
        assert_eq!(normalize_phone("+49 170 123-4567").unwrap(), "491701234567");
        assert_eq!(normalize_phone("0049 170 1234567").unwrap(), "491701234567");
        assert_eq!(normalize_phone("+1 (202) 555-0199").unwrap(), "12025550199");
        assert!(normalize_phone("").is_err());
        assert!(normalize_phone("01701234567").is_err());
        assert!(normalize_phone("12345").is_err());
        assert!(normalize_phone("+49abc123456").is_err());
    }

    #[test]
    fn safe_ui_json_never_exposes_raw_phone_or_secret() {
        let cfg = TwoFactorConfig {
            phone_digits: "491701234567".into(),
            vonage_api_key: "ab12cd34".into(),
            vonage_api_secret: "SuperSecretToken99".into(),
            vonage_from: "Atoshi".into(),
        };
        let ui = cfg.safe_ui_json();
        let serialized = ui.to_string();
        assert_eq!(ui["enrolled"], true);
        assert_eq!(ui["phone_masked"], "•••••••••567");
        assert!(!serialized.contains("491701234567"));
        assert!(!serialized.contains("SuperSecretToken99"));
        assert!(!serialized.contains("ab12cd34"));
    }

    #[test]
    fn otp_challenge_verifies_once_and_limits_attempts() {
        let id = register_challenge("482910".into(), ChallengePurpose::SwitchToCloud).unwrap();
        // Wrong code decrements attempts.
        assert!(verify_challenge(&id, "000000").is_err());
        // Right code succeeds and consumes the challenge.
        assert_eq!(verify_challenge(&id, "482910").unwrap(), ChallengePurpose::SwitchToCloud);
        // Replay is rejected.
        assert!(verify_challenge(&id, "482910").is_err());
    }

    #[test]
    fn otp_challenge_locks_out_after_five_wrong_guesses() {
        let id = register_challenge("112233".into(), ChallengePurpose::SwitchToCloud).unwrap();
        for _ in 0..5 {
            assert!(verify_challenge(&id, "999999").is_err());
        }
        // Even the real code is rejected once locked out.
        assert!(verify_challenge(&id, "112233").is_err());
    }

    #[test]
    fn switch_token_is_single_use() {
        let tok = issue_switch_token().unwrap();
        assert!(consume_switch_token(&tok));
        assert!(!consume_switch_token(&tok));
        assert!(!consume_switch_token(""));
    }

    #[test]
    fn vonage_payloads_match_messages_and_legacy_sms_specs() {
        let m = build_messages_api_payload("Atoshi", "491701234567", "Code 123456");
        assert_eq!(m["channel"], "sms");
        assert_eq!(m["message_type"], "text");
        assert_eq!(m["to"], "491701234567");
        assert_eq!(m["from"], "Atoshi");

        let s = build_legacy_sms_payload("k", "sec", "Atoshi", "491701234567", "Code 123456");
        assert_eq!(s["api_key"], "k");
        assert_eq!(s["api_secret"], "sec");
        assert_eq!(s["to"], "491701234567");
    }
}
