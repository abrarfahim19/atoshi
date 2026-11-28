//! What Agents get from the Twin: Ask answers and Read summaries.
//! Totals and fixed-list labels only; never sites, authors, posts, page text
//! or Private time (ADR 0002, ADR 0005).

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::decision::{DecisionModel, cosine, softmax};
use crate::embed::StaticModel;
use crate::topics::Topics;
use crate::labels::{Category, ContentType};
use crate::twin::{Node, Twin, confidence};
use crate::x::Mirror;

/// The most options one Ask may carry, as for the Decision Model.
pub const MAX_OPTIONS: usize = 16;
const ASK_TEMPERATURE: f32 = 0.02;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Taste,
    Habits,
    Time,
    XMirror,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Coarse,
    Detailed,
}

impl Part {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "taste" => Part::Taste,
            "habits" => Part::Habits,
            "time" => Part::Time,
            "x_mirror" => Part::XMirror,
            _ => return None,
        })
    }
}

/// Ranks the Agent's options by how well each fits the user's Taste: each
/// option is matched against the Topics (with their keywords) and the formats
/// the user spends time on. Returns (option index, probability rounded to
/// 0.05), best first.
pub fn ask(twin: &Twin, model: &StaticModel, topics: &Topics, options: &[String]) -> Result<Vec<(usize, f32)>, String> {
    if !(2..=MAX_OPTIONS).contains(&options.len()) {
        return Err(format!("give between 2 and {MAX_OPTIONS} options"));
    }
    let taste: Vec<(usize, f64)> =
        topic_shares(twin).into_iter().filter_map(|(name, share)| Some((topics.position(&name)?, share))).collect();
    let formats = format_vectors(twin, model);
    let total: f64 = taste.iter().map(|(_, share)| share).sum::<f64>() + formats.iter().map(|(_, w)| w).sum::<f64>();
    if total <= 0.0 {
        return Err("the Twin has no Taste yet".into());
    }
    let scores: Vec<f32> = options
        .iter()
        .map(|option| {
            let similarity = topics.similarities(model, option);
            let vector = model.embed(option);
            let topic_fit: f64 = taste.iter().map(|(index, share)| share * f64::from(similarity[*index].max(0.0))).sum();
            let format_fit: f64 = formats.iter().map(|(f, weight)| weight * f64::from(cosine(&vector, f).max(0.0))).sum();
            ((topic_fit + format_fit) / total) as f32
        })
        .collect();
    let mut ranking: Vec<(usize, f32)> =
        softmax(&scores, ASK_TEMPERATURE).into_iter().map(|p| (p * 20.0).round() / 20.0).enumerate().collect();
    ranking.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(ranking)
}

/// Sanitized Twin state for Decision Model `Ask` calls (totals and fixed labels
/// only; never sites, titles, authors, or Private time — ADR 0002).
pub fn twin_evidence(twin: &Twin) -> String {
    let round_pct = |s: f64| ((s * 20.0).round() / 20.0 * 100.0).round() as u32;
    let topics: Vec<String> = topic_shares(twin)
        .into_iter()
        .take(6)
        .map(|(name, share)| format!("{name} {}%", round_pct(share)))
        .collect();
    let formats: Vec<String> = twin
        .content_type_shares
        .iter()
        .filter(|(ct, _)| *ct != ContentType::Other)
        .take(4)
        .map(|(ct, share)| format!("{} {}%", ct.name(), round_pct(*share)))
        .collect();
    let intents: Vec<String> = twin
        .intent_shares
        .iter()
        .take(4)
        .map(|(intent, share)| format!("{} {}%", intent.name(), round_pct(*share)))
        .collect();
    format!(
        "{{topics: [{}], formats: [{}], task_intents: [{}], median_focus_min: {:.0}, checks: {}}}",
        topics.join(", "),
        formats.join(", "),
        intents.join(", "),
        (twin.focus.median_run / 60.0).round(),
        twin.checks.count,
    )
}

/// Ranks the Agent's options using a question-aware `DecisionModel` (Distil SLM
/// or Google Gemini Decision 1) over sanitized Twin totals.
pub fn ask_with_decider(
    twin: &Twin,
    decider: &dyn DecisionModel,
    question: &str,
    options: &[String],
) -> Result<Vec<(usize, f32)>, String> {
    if !(2..=MAX_OPTIONS).contains(&options.len()) {
        return Err(format!("give between 2 and {MAX_OPTIONS} options"));
    }
    if twin.root.weight <= 0.0 {
        return Err("the Twin has no Taste yet".into());
    }
    let evidence = twin_evidence(twin);
    let refs: Vec<&str> = options.iter().map(String::as_str).collect();
    let probs = decider.decide(&evidence, question, &refs);
    if probs.len() != options.len() {
        return Err("Decision Model returned an invalid option count".into());
    }
    let mut ranking: Vec<(usize, f32)> = probs
        .into_iter()
        .map(|p| (p * 20.0).round() / 20.0)
        .enumerate()
        .collect();
    ranking.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(ranking)
}

/// A summary of one part of the Twin at one level.
pub fn read(twin: &Twin, part: Part, level: Level) -> Value {
    let rounded = |share: f64| (share * 20.0).round() / 20.0;
    match part {
        Part::Taste => {
            let topics = topic_shares(twin);
            let formats: Vec<(ContentType, f64)> =
                twin.content_type_shares.iter().copied().filter(|(ct, _)| *ct != ContentType::Other).collect();
            match level {
                Level::Coarse => json!({
                    "topics": topics.iter().take(5).map(|(name, _)| name).collect::<Vec<_>>(),
                    "formats": formats.iter().take(2).map(|(ct, _)| ct.name()).collect::<Vec<_>>(),
                }),
                Level::Detailed => json!({
                    "topics": topics.iter().take(10).map(|(name, share)| json!({"topic": name, "share": rounded(*share)})).collect::<Vec<_>>(),
                    "formats": formats.iter().map(|(ct, share)| json!({"format": ct.name(), "share": rounded(*share)})).collect::<Vec<_>>(),
                    "confidence": rounded(confidence(twin.root.evidence)),
                }),
            }
        }
        Part::Habits => {
            let minutes = |secs: f64| (secs / 60.0).round();
            match level {
                Level::Coarse => json!({
                    "focus": if twin.focus.median_run >= 20.0 * 60.0 { "long runs" } else if twin.focus.median_run >= 5.0 * 60.0 { "medium runs" } else { "short bursts" },
                    "checking": if twin.checks.count >= 20 { "often" } else if twin.checks.count >= 5 { "sometimes" } else { "rarely" },
                }),
                Level::Detailed => json!({
                    "median_focus_minutes": minutes(twin.focus.median_run),
                    "longest_focus_minutes": minutes(twin.focus.longest_run),
                    "breaks": twin.focus.breaks,
                    "checks": twin.checks.count,
                    "task_intents": twin.intent_shares.iter().take(6).map(|(i, s)| json!({"intent": i.name(), "share": rounded(*s)})).collect::<Vec<_>>(),
                }),
            }
        }
        Part::Time => {
            let shared: Vec<(Category, f64)> =
                twin.category_shares.iter().copied().filter(|(category, _)| *category != Category::Private).collect();
            match level {
                Level::Coarse => json!({ "mostly": shared.iter().take(3).map(|(c, _)| c.name()).collect::<Vec<_>>() }),
                Level::Detailed => json!({
                    "categories": shared.iter().map(|(c, share)| json!({"category": c.name(), "share": rounded(*share)})).collect::<Vec<_>>(),
                    "activity_minutes": twin.activity_time.iter().map(|(a, secs)| json!({"activity": a.name(), "minutes": (secs / 60.0).round()})).collect::<Vec<_>>(),
                }),
            }
        }
        Part::XMirror => json!({ "status": "use read_mirror" }),
    }
}

/// A summary of the X Mirror: Topics, Formats, Engagement and Rhythm.
/// Authors stay on this machine (ADR 0002).
pub fn read_mirror(mirror: &Mirror, level: Level) -> Value {
    let rounded = |share: f64| (share * 20.0).round() / 20.0;
    let shares = |facet: &str| -> Vec<(String, f64)> {
        let Some(node) = mirror.facet(facet) else { return Vec::new() };
        let total: f64 = node.children.iter().map(|c| c.weight).sum();
        node.children
            .iter()
            .filter(|child| child.weight > 0.0)
            .map(|child: &Node| (child.name.clone(), if total > 0.0 { child.weight / total } else { 0.0 }))
            .collect()
    };
    let names = |facet: &str, n: usize| shares(facet).into_iter().take(n).map(|(name, _)| name).collect::<Vec<_>>();
    let as_shares = |facet: &str, key: &str| {
        shares(facet).into_iter().map(|(name, share)| json!({key: name, "share": rounded(share)})).collect::<Vec<_>>()
    };
    match level {
        Level::Coarse => json!({
            "topics": names("Topics", 5),
            "formats": names("Formats", 2),
            "most_active": names("Rhythm", 1),
        }),
        Level::Detailed => {
            let per_100 = mirror.facet("Engagement").map(|node| {
                node.children
                    .iter()
                    .map(|action| (action.name.clone(), json!((action.evidence / mirror.viewable_posts.max(1.0) * 100.0).round())))
                    .collect::<serde_json::Map<_, _>>()
            });
            json!({
                "topics": as_shares("Topics", "topic"),
                "formats": as_shares("Formats", "format"),
                "rhythm": as_shares("Rhythm", "part_of_day"),
                "actions_per_100_posts": per_100,
                "skim_share": rounded(mirror.skim_share),
                "confidence": rounded(mirror.root.confidence()),
            })
        }
    }
}

/// Topics across Categories with their share of Topic time, largest first.
fn topic_shares(twin: &Twin) -> Vec<(String, f64)> {
    let mut totals: HashMap<String, f64> = HashMap::new();
    for category in &twin.root.children {
        if category.name == Category::Private.name() {
            continue;
        }
        for topic in category.children.iter().filter(|topic| topic.name != "Other") {
            *totals.entry(topic.name.clone()).or_default() += topic.weight;
        }
    }
    let sum: f64 = totals.values().sum();
    let mut shares: Vec<(String, f64)> = totals.into_iter().map(|(name, w)| (name, if sum > 0.0 { w / sum } else { 0.0 })).collect();
    shares.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    shares
}

/// The formats the user spends time on, as weighted vectors (a lighter pull than Topics).
fn format_vectors(twin: &Twin, model: &StaticModel) -> Vec<(Vec<f32>, f64)> {
    let mut vectors = Vec::new();
    for (content_type, share) in &twin.content_type_shares {
        let words = match content_type {
            ContentType::Video | ContentType::Short => "video watching clips",
            ContentType::Article => "article reading long text",
            ContentType::Thread => "discussion thread posts comments",
            ContentType::Docs => "documentation reference guide",
            ContentType::Code => "code programming repository",
            ContentType::Feed => "social feed posts",
            _ => continue,
        };
        vectors.push((model.embed(words), share * 0.3));
    }
    vectors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episode::{Episode, EpisodeKind, Metrics, Place};
    use crate::labels::{Activity, Label};
    use crate::store::{Record, Source};
    use crate::twin::View;
    use std::time::{Duration, UNIX_EPOCH};

    fn record(secs_ago: u64, url: &str, title: &str, category: Category, topic: &str) -> Record {
        let now = 1_800_000_000;
        let place = Place {
            app_id: "com.brave.Browser".into(),
            app_name: "Brave".into(),
            title: Some(title.into()),
            url: Some(url.into()),
        };
        Record {
            episode: Episode {
                start: UNIX_EPOCH + Duration::from_secs(now - secs_ago),
                end: UNIX_EPOCH + Duration::from_secs(now - secs_ago + 300),
                kind: EpisodeKind::Active(place),
                continued: false,
                metrics: Metrics { attended: Duration::from_secs(300), ..Metrics::default() },
            },
            label: Label { category, content_type: ContentType::Video, activity: Some(Activity::Watching) },
            topic: Some(topic.into()),
            intent: Some(crate::labels::Intent::DeepReading),
            source: Source::Live,
        }
    }

    fn twin() -> Twin {
        let records = vec![
            record(3600, "https://www.youtube.com/watch?v=1", "Secret talk by @someone", Category::Entertainment, "/Sports/Soccer"),
            record(7200, "https://news.example.com/2026/x", "Exclusive leak", Category::News, "/Computers & Electronics/Programming"),
            record(9000, "https://private.example.org/", "Private matter", Category::Private, "/News/Politics"),
        ];
        Twin::build(&records, UNIX_EPOCH + Duration::from_secs(1_800_000_000), View::Now)
    }

    /// ADR 0002: nothing an Agent receives may name a site, author, post or page text.
    #[test]
    fn read_answers_carry_no_sites_authors_titles_or_private_time() {
        let twin = twin();
        for part in [Part::Taste, Part::Habits, Part::Time, Part::XMirror] {
            for level in [Level::Coarse, Level::Detailed] {
                let text = read(&twin, part, level).to_string();
                for leak in ["http", "://", ".com", ".org", "youtube", "@", "Secret", "Exclusive", "Private", "Politics"] {
                    assert!(!text.contains(leak), "{part:?}/{level:?} leaked `{leak}`: {text}");
                }
            }
        }
    }

    #[test]
    fn the_x_mirror_summary_names_no_authors() {
        use crate::x::{XBatch, XPost};
        let post = XPost {
            author: Some("rustlang".into()),
            format: "video".into(),
            topic: Some("/Sports/Soccer".into()),
            seen: Duration::from_secs(5),
            viewable: true,
            actions: vec!["like".into()],
        };
        let batch = XBatch { at: UNIX_EPOCH + Duration::from_secs(1_800_000_000 - 60), hour: 21, surface: "for_you".into(), posts: vec![post] };
        let mirror = Mirror::build(&[batch], UNIX_EPOCH + Duration::from_secs(1_800_000_000), View::Now);
        for level in [Level::Coarse, Level::Detailed] {
            let text = read_mirror(&mirror, level).to_string();
            assert!(!text.contains("rustlang") && !text.contains('@'), "{text}");
            assert!(text.contains("Soccer"), "{text}");
        }
    }

    #[test]
    fn taste_coarse_names_topics_without_numbers() {
        let taste = read(&twin(), Part::Taste, Level::Coarse);
        let topics: Vec<&str> = taste["topics"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(topics.contains(&"Soccer") && topics.contains(&"Programming"));
        assert!(!taste.to_string().chars().any(|c| c.is_ascii_digit()));
    }

    #[test]
    fn asking_with_too_many_options_is_refused() {
        let Some(model) = test_model() else { return };
        let topics = Topics::new(include_str!("../../../data/topics.tsv"), &model).unwrap();
        let options: Vec<String> = (0..17).map(|i| format!("option {i}")).collect();
        assert!(ask(&twin(), &model, &topics, &options).is_err());
    }

    #[test]
    fn ask_ranks_options_by_taste() {
        let Some(model) = test_model() else { return };
        let topics = Topics::new(include_str!("../../../data/topics.tsv"), &model).unwrap();
        let options = vec!["a knitting pattern for winter scarves".to_string(), "Champions League football highlights".to_string()];
        let ranking = ask(&twin(), &model, &topics, &options).unwrap();
        assert_eq!(ranking[0].0, 1, "{ranking:?}");
        let short = vec!["Knitting".to_string(), "Rust async".to_string()];
        let ranking = ask(&twin(), &model, &topics, &short).unwrap();
        assert_eq!(ranking[0].0, 1, "{ranking:?}");
        assert!(ranking[0].1 >= 0.6, "{ranking:?}");
        assert!(ranking.iter().all(|(_, p)| (p * 20.0 - (p * 20.0).round()).abs() < 1e-4));
    }

    #[test]
    fn twin_evidence_and_decider_ask_leak_no_sites_or_private_topics() {
        struct QuestionAwareFake;
        impl DecisionModel for QuestionAwareFake {
            fn decide(&self, state: &str, question: &str, options: &[&str]) -> Vec<f32> {
                for leak in ["http", "youtube", "example", "Secret", "Private", "Politics"] {
                    assert!(!state.contains(leak), "twin_evidence leaked `{leak}`: {state}");
                }
                if question.contains("light break") {
                    vec![0.1, 0.9][..options.len()].to_vec()
                } else {
                    vec![0.85, 0.15][..options.len()].to_vec()
                }
            }
        }
        let t = twin();
        let opts = vec!["45m Rust compiler talk".to_string(), "4m Champions League clip".to_string()];
        let work = ask_with_decider(&t, &QuestionAwareFake, "deep coding session", &opts).unwrap();
        let brk = ask_with_decider(&t, &QuestionAwareFake, "8 min light break", &opts).unwrap();
        assert_eq!(work[0].0, 0);
        assert_eq!(brk[0].0, 1);
    }

    fn test_model() -> Option<StaticModel> {
        let home = std::env::var("HOME").ok()?;
        let dir = std::path::PathBuf::from(home).join("Library/Application Support/Atoshi/models/potion-base-8M");
        dir.join("model.safetensors").exists().then(|| StaticModel::load(&dir).unwrap())
    }
}
