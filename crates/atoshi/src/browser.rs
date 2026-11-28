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
        _ => None,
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
    fn browser_internal_pages_and_unknown_messages_are_ignored() {
        for frame in [
            br#"{"type":"page","url":"brave://newtab/","title":"New Tab"}"#.as_slice(),
            br#"{"type":"something-else"}"#,
            b"not json",
        ] {
            assert!(signal(frame, SystemTime::UNIX_EPOCH).is_none());
        }
    }
}
