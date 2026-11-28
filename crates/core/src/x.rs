//! X: what the user sees and does on x.com, kept as meaning (no post text,
//! no post ids), and the Mirror Lens that rebuilds the kind of profile X keeps
//! about them (GLOSSARY: Mirror; docs/research/x-mirror.md).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::seal::{Sealer, corrupt};
use crate::store::{civil_date, day_number};
use crate::twin::{Node, View};

/// One post as Atoshi keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct XPost {
    /// The author's handle; stays on this machine (ADR 0002).
    pub author: Option<String>,
    /// text, image, video, link or quote.
    pub format: String,
    /// The Topic path, `None` when unclear or private.
    pub topic: Option<String>,
    pub seen: Duration,
    /// At least half on screen for a continuous second (two for video).
    pub viewable: bool,
    pub actions: Vec<String>,
}

/// The posts seen in one stretch on X.
#[derive(Debug, Clone, PartialEq)]
pub struct XBatch {
    pub at: SystemTime,
    /// Local hour of day, 0–23.
    pub hour: u8,
    /// for_you, following, search, post, profile or other.
    pub surface: String,
    pub posts: Vec<XPost>,
}

/// An action's weight relative to a like, from X's published ranking weights
/// (Nov 2026), capped at ±10 because X's weights apply to rare-event probabilities.
pub fn action_weight(action: &str) -> f64 {
    match action {
        "like" => 1.0,
        "repost" => 1.4,
        "bookmark" => 2.0,
        "share" => 3.0,
        "follow" => 5.6,
        "reply" => 7.1,
        "not_interested" | "mute" | "block" | "report" => -10.0,
        _ => 0.0,
    }
}

/// X batches in sealed day files, like the store.
pub struct XLog {
    dir: PathBuf,
    sealer: Sealer,
}

impl XLog {
    pub fn open(dir: impl Into<PathBuf>, key: &[u8; 32]) -> io::Result<Self> {
        let dir = dir.into();
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        Ok(Self { dir, sealer: Sealer::new(key) })
    }

    pub fn append(&self, batch: &XBatch) -> io::Result<()> {
        let plain = serde_json::to_vec(&batch.to_json()).map_err(io::Error::other)?;
        self.sealer.append(&self.dir.join(format!("{}.sealed", civil_date(day_number(batch.at)))), &plain)
    }

    pub fn read_all(&self) -> io::Result<Vec<XBatch>> {
        let mut days: Vec<PathBuf> = fs::read_dir(&self.dir)?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "sealed"))
            .collect();
        days.sort();
        let mut batches = Vec::new();
        for day in days {
            for plain in self.sealer.read(&day)? {
                let value: Value = serde_json::from_slice(&plain).map_err(|_| corrupt(&day))?;
                batches.push(XBatch::from_json(&value).ok_or_else(|| corrupt(&day))?);
            }
        }
        Ok(batches)
    }
}

impl XBatch {
    fn to_json(&self) -> Value {
        json!({
            "at": self.at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
            "hour": self.hour,
            "surface": self.surface,
            "posts": self.posts.iter().map(|p| json!({
                "author": p.author, "format": p.format, "topic": p.topic,
                "seen_ms": p.seen.as_millis() as u64, "viewable": p.viewable, "actions": p.actions,
            })).collect::<Vec<_>>(),
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let posts = v.get("posts")?.as_array()?.iter().map(|p| {
            Some(XPost {
                author: p.get("author").and_then(Value::as_str).map(String::from),
                format: p.get("format")?.as_str()?.to_string(),
                topic: p.get("topic").and_then(Value::as_str).map(String::from),
                seen: Duration::from_millis(p.get("seen_ms")?.as_u64()?),
                viewable: p.get("viewable")?.as_bool()?,
                actions: p.get("actions")?.as_array()?.iter().filter_map(|a| a.as_str().map(String::from)).collect(),
            })
        });
        Some(Self {
            at: UNIX_EPOCH + Duration::from_millis(v.get("at")?.as_u64()?),
            hour: u8::try_from(v.get("hour")?.as_u64()?).ok()?,
            surface: v.get("surface")?.as_str()?.to_string(),
            posts: posts.collect::<Option<Vec<_>>>()?,
        })
    }
}

/// The X Mirror as of `now`, in one View: You on X → Topics, Authors,
/// Formats, Engagement, Rhythm.
#[derive(Debug, Clone)]
pub struct Mirror {
    pub view: View,
    pub root: Node,
    /// Posts seen long enough to count, decayed.
    pub viewable_posts: f64,
    /// Share of seen posts scrolled past in under a second.
    pub skim_share: f64,
}

impl Mirror {
    pub fn build(batches: &[XBatch], now: SystemTime, view: View) -> Self {
        let window = match view {
            View::Now => Some(Duration::from_secs(28 * 86_400)),
            View::LongTerm => None,
        };
        let half_life = match view {
            View::Now => 7.0,
            View::LongTerm => 90.0,
        };
        let mut facets: Vec<HashMap<String, (f64, f64)>> = vec![HashMap::new(); 5];
        let (mut seen, mut skimmed, mut viewable_posts) = (0.0, 0.0, 0.0);
        for batch in batches {
            let age = now.duration_since(batch.at).unwrap_or_default();
            if window.is_some_and(|window| age > window) {
                continue;
            }
            let decay = 0.5f64.powf(age.as_secs_f64() / 86_400.0 / half_life);
            for post in &batch.posts {
                seen += decay;
                if !post.viewable {
                    skimmed += decay;
                }
                let actions: f64 = post.actions.iter().map(|a| action_weight(a)).sum();
                if !post.viewable && actions == 0.0 {
                    continue;
                }
                viewable_posts += decay;
                let value = ((1.0 + post.seen.as_secs_f64()).ln() + actions) * decay;
                let mut add = |facet: usize, name: &str, weight: f64| {
                    let entry = facets[facet].entry(name.to_string()).or_default();
                    entry.0 += weight;
                    entry.1 += decay;
                };
                if let Some(topic) = &post.topic {
                    add(0, topic.rsplit('/').next().unwrap_or(topic), value);
                }
                if let Some(author) = &post.author {
                    add(1, &format!("@{author}"), value);
                }
                add(2, &post.format, post.seen.as_secs_f64() * decay);
                for action in &post.actions {
                    add(3, action, decay);
                }
                add(4, rhythm(batch.hour), post.seen.as_secs_f64() * decay);
            }
        }
        let mut root = Node { name: "You on X".into(), weight: viewable_posts, evidence: viewable_posts, children: Vec::new() };
        for (name, facet) in ["Topics", "Authors", "Formats", "Engagement", "Rhythm"].into_iter().zip(facets) {
            let mut children: Vec<Node> = facet
                .into_iter()
                .map(|(name, (weight, evidence))| Node { name, weight: weight.max(0.0), evidence, children: Vec::new() })
                .collect();
            children.sort_by(|a, b| b.weight.total_cmp(&a.weight).then(a.name.cmp(&b.name)));
            let weight = children.iter().map(|c| c.weight).sum();
            let evidence = children.iter().map(|c| c.evidence).sum::<f64>().min(viewable_posts.max(0.0));
            root.children.push(Node { name: name.into(), weight, evidence, children });
        }
        Self { view, root, viewable_posts, skim_share: if seen > 0.0 { skimmed / seen } else { 0.0 } }
    }

    pub fn facet(&self, name: &str) -> Option<&Node> {
        self.root.children.iter().find(|facet| facet.name == name)
    }
}

fn rhythm(hour: u8) -> &'static str {
    match hour {
        6..=11 => "Morning",
        12..=17 => "Afternoon",
        18..=23 => "Evening",
        _ => "Night",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(author: &str, format: &str, topic: &str, seen_ms: u64, actions: &[&str]) -> XPost {
        XPost {
            author: Some(author.into()),
            format: format.into(),
            topic: Some(topic.into()),
            seen: Duration::from_millis(seen_ms),
            viewable: seen_ms >= 1000,
            actions: actions.iter().map(|a| a.to_string()).collect(),
        }
    }

    fn batch(secs_ago: u64, posts: Vec<XPost>) -> XBatch {
        XBatch { at: UNIX_EPOCH + Duration::from_secs(1_800_000_000 - secs_ago), hour: 22, surface: "for_you".into(), posts }
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    #[test]
    fn the_mirror_has_five_facets_led_by_what_held_attention() {
        let batches = vec![batch(600, vec![
            post("rustlang", "text", "/Computers & Electronics/Programming/Programming Languages", 9000, &["like"]),
            post("rustlang", "video", "/Computers & Electronics/Programming/Programming Languages", 20_000, &[]),
            post("footy", "image", "/Sports/Soccer", 1500, &[]),
            post("spam", "text", "/Finance/Cryptocurrency", 300, &[]),
        ])];
        let mirror = Mirror::build(&batches, now(), View::Now);
        let names: Vec<&str> = mirror.root.children.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Topics", "Authors", "Formats", "Engagement", "Rhythm"]);
        assert_eq!(mirror.facet("Topics").unwrap().children[0].name, "Programming Languages");
        assert_eq!(mirror.facet("Authors").unwrap().children[0].name, "@rustlang");
        assert_eq!(mirror.facet("Formats").unwrap().children[0].name, "video");
        assert_eq!(mirror.facet("Rhythm").unwrap().children[0].name, "Evening");
        assert!((mirror.skim_share - 0.25).abs() < 1e-9);
    }

    #[test]
    fn not_interested_pushes_a_topic_down() {
        let batches = vec![batch(60, vec![
            post("a", "text", "/Finance/Cryptocurrency", 5000, &["not_interested"]),
            post("b", "text", "/Sports/Soccer", 2000, &[]),
        ])];
        let mirror = Mirror::build(&batches, now(), View::Now);
        let topics = &mirror.facet("Topics").unwrap().children;
        assert_eq!(topics[0].name, "Soccer");
        assert_eq!(topics.iter().find(|t| t.name == "Cryptocurrency").unwrap().weight, 0.0);
    }

    #[test]
    fn confidence_grows_with_more_time_on_x() {
        let ten_minutes = vec![batch(60, (0..20).map(|i| post(&format!("a{i}"), "text", "/Sports/Soccer", 3000, &[])).collect())];
        let an_hour = vec![batch(60, (0..200).map(|i| post(&format!("a{i}"), "text", "/Sports/Soccer", 3000, &[])).collect())];
        let early = Mirror::build(&ten_minutes, now(), View::Now).facet("Topics").unwrap().confidence();
        let later = Mirror::build(&an_hour, now(), View::Now).facet("Topics").unwrap().confidence();
        assert!(later > early, "{later} vs {early}");
    }

    #[test]
    fn batches_round_trip_sealed_without_post_text() {
        let dir = std::env::temp_dir().join(format!("atoshi-x-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let log = XLog::open(&dir, &[6; 32]).unwrap();
        let batches = vec![batch(60, vec![post("rustlang", "text", "/Sports/Soccer", 3000, &["like"])])];
        log.append(&batches[0]).unwrap();
        assert_eq!(log.read_all().unwrap(), batches);
        let day = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        assert!(!String::from_utf8_lossy(&fs::read(day).unwrap()).contains("rustlang"));
    }
}
