//! Plain-text rendering of Episodes for the terminal.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use atoshi_core::{Episode, EpisodeKind, Intent, Label};

#[cfg(test)]
use crate::data;

#[cfg(test)]
pub fn episode_line(episode: &Episode) -> String {
    let (label, topic) = data::meaning(episode);
    let intent = Intent::heuristic(
        label,
        episode.metrics.keys,
        episode.metrics.attended.as_secs(),
        episode.metrics.max_scroll_pct,
    );
    episode_line_with(episode, label, topic.as_deref(), intent)
}

pub fn episode_line_with(
    episode: &Episode,
    label: Label,
    topic: Option<&str>,
    intent: Option<Intent>,
) -> String {
    let when = format!("{} {:>7}", clock(episode.start), span(episode.duration()));
    let link = if episode.continued { "↳ " } else { "" };
    match &episode.kind {
        EpisodeKind::Break => format!("{when}  {link}Break"),
        EpisodeKind::Active(place) => {
            let mut what = place.app_name.clone();
            if let Some(title) = &place.title {
                what.push_str(&format!(" · {title}"));
            }
            if let Some(url) = &place.url {
                what.push_str(&format!(" · {url}"));
            }
            let activity = label.activity.map(|a| a.name()).unwrap_or("—");
            let intent_tag = intent.map(|i| format!(" · {}", i.name())).unwrap_or_default();
            let topic = topic.map(|path| format!(" · {}", path.rsplit('/').next().unwrap_or(path))).unwrap_or_default();
            let m = &episode.metrics;
            let page_meta = if m.max_scroll_pct > 0 || m.words > 0 {
                format!(" · {}% read · {}w", m.max_scroll_pct, m.words)
            } else {
                String::new()
            };
            format!(
                "{when}  {link}{what}  ⟨{} · {} · {activity}{intent_tag}{topic}⟩  [attended {} · {} keys · {} clicks · {} scrolls{page_meta}]",
                label.category,
                label.content_type,
                span(m.attended),
                m.keys,
                m.clicks,
                m.scrolls
            )
        }
    }
}

fn span(duration: Duration) -> String {
    let secs = duration.as_secs();
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m{:02}s", secs / 60, secs % 60),
        _ => format!("{}h{:02}m", secs / 3600, secs % 3600 / 60),
    }
}

pub fn clock(t: SystemTime) -> String {
    let tm = local(t);
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// The local calendar day, as (year, day of year).
pub fn local_day(t: SystemTime) -> (i32, i32) {
    let tm = local(t);
    (tm.tm_year, tm.tm_yday)
}

/// A short duration for people: `45s`, `12m`, `1h 05m`.
pub fn short(duration: Duration) -> String {
    let secs = duration.as_secs();
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

/// The local hour of day, 0–23.
pub fn local_hour(t: SystemTime) -> u8 {
    local(t).tm_hour as u8
}

fn local(t: SystemTime) -> libc::tm {
    let secs = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm) };
    tm
}

#[cfg(test)]
mod tests {
    use super::*;
    use atoshi_core::{Metrics, Place};

    #[test]
    fn an_episode_line_shows_category_content_type_and_activity() {
        let place = Place {
            app_id: "com.brave.Browser".into(),
            app_name: "Brave Browser".into(),
            title: Some("Home / X".into()),
            url: Some("https://x.com/home".into()),
        };
        let episode = Episode {
            start: UNIX_EPOCH,
            end: UNIX_EPOCH + Duration::from_secs(90),
            kind: EpisodeKind::Active(place),
            continued: false,
            metrics: Metrics::default(),
        };
        assert!(episode_line(&episode).contains("⟨Social · Feed · Scrolling · FeedSkimming⟩"));
    }

    #[test]
    fn an_article_line_shows_its_topic_when_the_model_is_present() {
        if data::topic_model().is_none() {
            return;
        }
        let place = Place {
            app_id: "com.brave.Browser".into(),
            app_name: "Brave Browser".into(),
            title: Some("Rust async explained: futures, executors and pinning | Medium".into()),
            url: Some("https://medium.com/@someone/rust-async-explained".into()),
        };
        let episode = Episode {
            start: UNIX_EPOCH,
            end: UNIX_EPOCH + Duration::from_secs(90),
            kind: EpisodeKind::Active(place),
            continued: false,
            metrics: Metrics::default(),
        };
        let line = episode_line(&episode);
        assert!(line.contains("Article · Reading") && line.contains("Programming Languages"), "{line}");
    }
}
