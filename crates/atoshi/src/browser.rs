//! Messages from the browser extension Sensor. Schemas:
//! `{"type": "page", "url", "title", "transition"}` becomes a Signal;
//! `{"type": "backfill", "visits": [{"url", "title", "time" (ms)}]}` becomes Visits.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use atoshi_core::{Signal, SignalKind};
use serde_json::Value;

/// One past visit from the browser's history, for Backfill.
#[derive(Debug, Clone, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub at: SystemTime,
}

/// The visits in a `backfill` message; `None` for any other message.
pub fn backfill(frame: &[u8]) -> Option<Vec<Visit>> {
    let message: Value = serde_json::from_slice(frame).ok()?;
    if message.get("type")?.as_str()? != "backfill" {
        return None;
    }
    let visits = message.get("visits")?.as_array()?;
    Some(
        visits
            .iter()
            .filter_map(|visit| {
                let url = visit.get("url")?.as_str()?;
                if !(url.starts_with("https://") || url.starts_with("http://")) {
                    return None;
                }
                Some(Visit {
                    url: url.to_string(),
                    title: visit.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
                    at: UNIX_EPOCH + Duration::from_millis(visit.get("time")?.as_u64()?),
                })
            })
            .collect(),
    )
}

/// A post as the X adapter reports it. Its text is used once, in memory, to
/// pick a Topic, and is never stored.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenPost {
    pub author: Option<String>,
    pub format: String,
    pub text: String,
    pub visible: Duration,
    pub viewable: bool,
    pub actions: Vec<String>,
}

/// The posts in an `x_batch` message and the surface they were seen on.
pub fn x_batch(frame: &[u8]) -> Option<(String, Vec<SeenPost>)> {
    let message: Value = serde_json::from_slice(frame).ok()?;
    if message.get("type")?.as_str()? != "x_batch" {
        return None;
    }
    let surface = message.get("surface").and_then(Value::as_str).unwrap_or("other").to_string();
    let posts = message
        .get("posts")?
        .as_array()?
        .iter()
        .filter_map(|post| {
            Some(SeenPost {
                author: post.get("author").and_then(Value::as_str).map(String::from),
                format: post.get("format")?.as_str()?.to_string(),
                text: post.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
                visible: Duration::from_millis(post.get("visible_ms")?.as_u64()?),
                viewable: post.get("viewable")?.as_bool()?,
                actions: post
                    .get("actions")?
                    .as_array()?
                    .iter()
                    .filter_map(|action| action.as_str().map(String::from))
                    .collect(),
            })
        })
        .collect();
    Some((surface, posts))
}

/// One extension message as a Signal; `None` for anything Atoshi ignores.
pub fn signal(frame: &[u8], at: SystemTime) -> Option<Signal> {
    let message: Value = serde_json::from_slice(frame).ok()?;
    let text = |key: &str| message.get(key).and_then(Value::as_str);
    match text("type")? {
        "page" => {
            let url = text("url")?;
            // Browser-internal pages (brave://, chrome-extension://, about:) are not browsing.
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return None;
            }
            let kind = SignalKind::Page {
                url: url.to_string(),
                title: text("title").unwrap_or_default().to_string(),
                transition: text("transition").map(String::from),
            };
            Some(Signal { at, kind })
        }
        "page_summary" => {
            let url = text("url")?;
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return None;
            }
            let words = message.get("words").and_then(Value::as_u64).unwrap_or(0).min(u64::from(u32::MAX)) as u32;
            let scroll = message.get("max_scroll").and_then(Value::as_f64).unwrap_or(0.0);
            let max_scroll_pct = (scroll * 100.0).round().clamp(0.0, 100.0) as u8;
            let video_playing = message.get("video_playing").and_then(Value::as_bool).unwrap_or(false);
            let kind = SignalKind::PageSummary {
                url: url.to_string(),
                og_type: text("og_type").map(String::from),
                ld_type: text("ld_type").map(String::from),
                words,
                max_scroll_pct,
                video_playing,
            };
            Some(Signal { at, kind })
        }
        _ => None,
    }
}

/// Parses an external adapter JSON frame (`atoshi ingest`) into one or more
/// OS-neutral `Signal`s. Never accepts raw body text or keystrokes—only app/page
/// metadata, counts, idle seconds, and display-awake flags.
pub fn adapter_signals(frame: &[u8], at: SystemTime) -> Vec<Signal> {
    if let Some(sig) = signal(frame, at) {
        return vec![sig];
    }
    let Ok(message) = serde_json::from_slice::<Value>(frame) else {
        return Vec::new();
    };
    let text = |key: &str| message.get(key).and_then(Value::as_str);
    let u64_val = |key: &str| message.get(key).and_then(Value::as_u64).unwrap_or(0);
    match text("type") {
        Some("app") => {
            let Some(app_name) = text("app_name").or_else(|| text("app")) else {
                return Vec::new();
            };
            let app_id = text("app_id").unwrap_or(app_name).to_string();
            let pid = u64_val("pid").min(u64::from(u32::MAX)) as u32;
            let mut out = vec![Signal {
                at,
                kind: SignalKind::AppFocus {
                    app_id,
                    app_name: app_name.to_string(),
                    pid,
                },
            }];
            if let Some(title) = text("title")
                && !title.is_empty()
            {
                out.push(Signal {
                    at,
                    kind: SignalKind::WindowTitle { title: title.to_string() },
                });
            }
            let (keys, clicks, scrolls) = (u64_val("keys"), u64_val("clicks"), u64_val("scrolls"));
            if keys > 0 || clicks > 0 || scrolls > 0 {
                out.push(Signal {
                    at,
                    kind: SignalKind::InputCounts { keys, clicks, scrolls },
                });
            }
            out
        }
        Some("input") => {
            let (keys, clicks, scrolls) = (u64_val("keys"), u64_val("clicks"), u64_val("scrolls"));
            if keys == 0 && clicks == 0 && scrolls == 0 {
                Vec::new()
            } else {
                vec![Signal { at, kind: SignalKind::InputCounts { keys, clicks, scrolls } }]
            }
        }
        Some("idle") => vec![Signal { at, kind: SignalKind::Idle { seconds: u64_val("seconds") } }],
        Some("awake") => {
            let awake = message.get("awake").and_then(Value::as_bool).unwrap_or(false);
            vec![Signal { at, kind: SignalKind::DisplayAwake { awake } }]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_message_becomes_a_page_signal() {
        let frame = br#"{"type":"page","url":"https://x.com/home","title":"Home / X","transition":"link"}"#;
        let signal = signal(frame, SystemTime::UNIX_EPOCH).expect("a Signal");
        assert_eq!(
            signal.kind,
            SignalKind::Page {
                url: "https://x.com/home".into(),
                title: "Home / X".into(),
                transition: Some("link".into())
            }
        );
    }

    #[test]
    fn a_backfill_message_becomes_visits() {
        let frame = br#"{"type":"backfill","visits":[
            {"url":"https://x.com/home","title":"Home / X","time":1764115200000},
            {"url":"brave://settings","title":"Settings","time":1764115201000}]}"#;
        let visits = backfill(frame).expect("visits");
        assert_eq!(visits.len(), 1);
        assert_eq!(visits[0].url, "https://x.com/home");
        assert!(backfill(br#"{"type":"page","url":"https://x.com"}"#).is_none());
    }

    #[test]
    fn an_x_batch_becomes_seen_posts() {
        let frame = br#"{"type":"x_batch","surface":"for_you","posts":[
            {"author":"rustlang","format":"video","text":"Rust 2.0","visible_ms":4200,"viewable":true,"actions":["like"]}]}"#;
        let (surface, posts) = x_batch(frame).expect("a batch");
        assert_eq!(surface, "for_you");
        assert_eq!(posts[0].actions, ["like"]);
        assert!(posts[0].viewable);
    }

    #[test]
    fn a_page_summary_message_becomes_a_page_summary_signal() {
        let frame = br#"{"type":"page_summary","url":"https://docs.rs/tokio","og_type":"article","ld_type":null,"words":1420,"max_scroll":0.78,"video_playing":false}"#;
        let signal = signal(frame, SystemTime::UNIX_EPOCH).expect("a PageSummary Signal");
        assert_eq!(
            signal.kind,
            SignalKind::PageSummary {
                url: "https://docs.rs/tokio".into(),
                og_type: Some("article".into()),
                ld_type: None,
                words: 1420,
                max_scroll_pct: 78,
                video_playing: false,
            }
        );
    }

    #[test]
    fn browser_internal_pages_and_unknown_messages_are_ignored() {
        for frame in [
            br#"{"type":"page","url":"brave://newtab/","title":"New Tab"}"#.as_slice(),
            br#"{"type":"something-else"}"#,
            b"not json",
        ] {
            assert!(signal(frame, SystemTime::UNIX_EPOCH).is_none());
        }
    }

    #[test]
    fn external_adapter_frames_parse_into_privacy_safe_signals() {
        let app = adapter_signals(
            br#"{"type":"app","app_id":"com.figma.Desktop","app_name":"Figma","title":"Design Spec","keys":12,"clicks":4,"secret_text":"ignored"}"#,
            SystemTime::UNIX_EPOCH,
        );
        assert_eq!(app.len(), 3);
        assert!(matches!(&app[0].kind, SignalKind::AppFocus { app_id, .. } if app_id == "com.figma.Desktop"));
        assert!(matches!(&app[1].kind, SignalKind::WindowTitle { title } if title == "Design Spec"));
        assert!(matches!(&app[2].kind, SignalKind::InputCounts { keys: 12, clicks: 4, scrolls: 0 }));

        let idle = adapter_signals(br#"{"type":"idle","seconds":240}"#, SystemTime::UNIX_EPOCH);
        assert_eq!(idle.len(), 1);
        assert_eq!(idle[0].kind, SignalKind::Idle { seconds: 240 });

        let awake = adapter_signals(br#"{"type":"awake","awake":true}"#, SystemTime::UNIX_EPOCH);
        assert_eq!(awake[0].kind, SignalKind::DisplayAwake { awake: true });
        assert!(adapter_signals(br#"{"type":"input","keys":0,"clicks":0}"#, SystemTime::UNIX_EPOCH).is_empty());
    }
}
