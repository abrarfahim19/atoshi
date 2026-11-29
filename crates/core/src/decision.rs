//! The Decision Model: a question about a state, answered by picking among
//! fixed options with a probability for each (Jev / SemIf style; ADR 0003).

use crate::embed::StaticModel;
use crate::episode::{Episode, EpisodeKind};
use crate::labels::{Category, Intent, Label};

/// Option letters `A`..`P` (up to 16 options, matching SemIf-OpenJev).
pub const LETTERS: [char; 16] = ['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P'];

/// Shared SemIf system prompt used identically in Distil Labs training, local
/// `llama-server` evaluation, and Atoshi's offline Decision Model backend.
pub const SEMIF_SYSTEM_PROMPT: &str = concat!(
    "You are Atoshi's calibrated System-One Decision Model for an on-device Digital Twin. ",
    "Read the Evidence, the Criterion question, and the lettered Options (A-P).\n",
    "Rules:\n",
    "1. Task Intent sequences: judge the whole Episode sequence and Metrics, never the domain alone:\n",
    "   - Debugging: any sequence triggered by an error, test/build failure, crash, or exception across terminal, docs, Q&A, issues, search, or videos.\n",
    "   - DocsLookup: consulting API/SDK/manual reference pages during normal coding with NO error or failure.\n",
    "   - CodeReview: inspecting pull requests, diffs, commits, or code changes with low typing (keys < 40).\n",
    "   - Writing: active authoring or coding with sustained typing (keys >= 100).\n",
    "   - DeepReading: sustained reading or full-lecture watching (>= 180s attended or >= 85% scroll on an article, paper, or full talk) without search/forum hopping.\n",
    "   - Research: search queries, forum/HN/Reddit/X threads, or multi-source exploration.\n",
    "   - Shopping: comparing products, reviews, or prices to buy.\n",
    "   - FeedSkimming: scrolling home/timeline feeds or short clips with brief per-item attention.\n",
    "2. Unknown App or Site Category: judge both unknown web domains and unknown native desktop/CLI apps (`native`) from app name, URL shape, title, and Metrics: Work (IDEs, terminals, dev/cloud/ops/design/productivity tools, file/system managers), Learning (courses, textbooks, flashcard/study apps, visual/math lessons), Reference (specs, compatibility tables, manuals, dictionaries), News (journalism/articles), Social (forums, fediverse, community timelines), Entertainment (cinema, media players, music/DAWs, games/chess, leisure streams), Shopping (stores, catalogs, hardware configurators), AI (LLM/ML platforms, AI IDEs/assistants, model playgrounds), Unclassified (OS lock screens like loginwindow, captive portals, localhost blank ports, unclear purpose).\n",
    "3. Twin Ask & Personal Taste Inference: obey explicit Criterion constraints first (time limits, break/relaxation vs focus, format requests, and 'no tech/coding' exclusions), then infer the best-fitting choice (including favorite movie/film vibes, books, music, activities, or archetypes) by synthesizing the user's Twin topic shares, formats, task intents, focus rhythm, and X Mirror signals.\n",
    "Reply with the single uppercase letter of the best option only (e.g. A, B, C), with no explanation, punctuation, or extra words."
);

pub trait DecisionModel {
    /// One probability per option, summing to 1, that it best answers
    /// `question` about `state`.
    fn decide(&self, state: &str, question: &str, options: &[&str]) -> Vec<f32>;
}

/// Formats `(state, question, options)` into the exact SemIf user prompt.
pub fn format_semif_prompt(state: &str, question: &str, options: &[&str]) -> String {
    let mut out = format!("Evidence: {state}\nCriterion: {question}\nOptions:\n");
    for (letter, option) in LETTERS.iter().zip(options.iter()) {
        out.push_str(&format!("{letter}: {option}\n"));
    }
    out.trim_end().to_string()
}

/// Privacy-safe structural shape of a URL (drops query values, IDs, and long slugs).
pub fn url_shape(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else { return String::new() };
    let rest = rest.split('#').next().unwrap_or(rest);
    let (host_part, tail) = match rest.find(['/', '?']) {
        Some(idx) => rest.split_at(idx),
        None => (rest, "/"),
    };
    let host = host_part
        .rsplit('@')
        .next()
        .unwrap_or(host_part)
        .split(':')
        .next()
        .unwrap_or(host_part)
        .to_ascii_lowercase();
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(&host);
    let (path, query) = match tail.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (tail, None),
    };
    let segments: Vec<&str> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .take(4)
        .map(|seg| {
            let numeric = seg.bytes().all(|b| b.is_ascii_digit());
            let long_slug = seg.len() > 20 || seg.matches('-').count() >= 2;
            let handle = seg.starts_with('@');
            if numeric || long_slug || handle { "*" } else { seg }
        })
        .collect();
    let shaped_path = if segments.is_empty() { "/".to_string() } else { format!("/{}", segments.join("/")) };
    let has_q = query.is_some_and(|q| q.split('&').any(|kv| kv.starts_with("q=") || kv.starts_with("query=") || kv.starts_with("search_query=")));
    if has_q { format!("{host}{shaped_path}?q=*") } else { format!("{host}{shaped_path}") }
}

/// Compact multi-Episode evidence string for Task Intent and Category decisions.
/// If `redact_titles` is true (for cloud opt-in), titles and raw hosts are omitted.
pub fn episode_evidence(history: &[Episode], current: &Episode, label: Label, redact_titles: bool) -> String {
    let mut items = Vec::new();
    for ep in history.iter().rev().take(2).rev().chain(std::iter::once(current)) {
        match &ep.kind {
            EpisodeKind::Break => items.push(format!("Break {}s", ep.duration().as_secs())),
            EpisodeKind::Active(place) => {
                let shape = place
                    .url
                    .as_deref()
                    .map(|u| if redact_titles { "web/*".to_string() } else { url_shape(u) })
                    .unwrap_or_else(|| "native".to_string());
                let title_part = match (&place.title, redact_titles) {
                    (Some(t), false) if !t.is_empty() => {
                        let clipped: String = t.chars().take(72).collect();
                        format!(" '{}'", clipped.replace('\'', ""))
                    }
                    _ => String::new(),
                };
                let m = &ep.metrics;
                items.push(format!(
                    "{} {}{} {}s keys={} clicks={} scroll={}% words={}",
                    place.app_name,
                    shape,
                    title_part,
                    m.attended.as_secs(),
                    m.keys,
                    m.clicks,
                    m.max_scroll_pct,
                    m.words
                ));
            }
        }
    }
    format!(
        "[{}] category={} content_type={}",
        items.join(" -> "),
        label.category.name(),
        label.content_type.name()
    )
}

/// Classifies the user's concrete `Intent` across recent Episodes.
pub fn decide_intent(
    decider: &dyn DecisionModel,
    history: &[Episode],
    current: &Episode,
    label: Label,
    redact_titles: bool,
) -> Option<(Intent, f32)> {
    if matches!(current.kind, EpisodeKind::Break) || label.category == Category::Private {
        return None;
    }
    let evidence = episode_evidence(history, current, label, redact_titles);
    let options: Vec<&str> = Intent::ALL.iter().map(|i| i.description()).collect();
    let probs = decider.decide(
        &evidence,
        "What concrete task is the user performing in the final Episode given this sequence?",
        &options,
    );
    let (best_idx, &best_p) = probs.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    Intent::ALL.get(best_idx).copied().map(|intent| (intent, best_p))
}

/// Resolves `Category::Unclassified` apps and domains via the Decision Model (P19).
pub fn decide_unknown_category(
    decider: &dyn DecisionModel,
    current: &Episode,
    label: Label,
    redact_titles: bool,
) -> Option<(Category, f32)> {
    if label.category != Category::Unclassified || matches!(current.kind, EpisodeKind::Break) {
        return None;
    }
    let is_native = matches!(&current.kind, EpisodeKind::Active(p) if p.url.is_none());
    let candidates = [
        (Category::Work, "Work: software engineering, IDEs, terminals, developer/design/productivity tools, cloud consoles, system utilities"),
        (Category::Learning, "Learning: tutorials, courses, educational lectures, study/flashcard apps, academic papers"),
        (Category::Reference, "Reference: documentation, wikis, dictionaries, API specs, manuals"),
        (Category::News, "News: journalism, current events, tech/world news articles, newsletters"),
        (Category::Social, "Social: social networks, community forums, microblogging, creator feeds"),
        (Category::Entertainment, "Entertainment: cinema, video/media players, music/audio apps, games, sports, leisure streams"),
        (Category::Shopping, "Shopping: e-commerce, product listings, marketplaces, hardware/software store"),
        (Category::AI, "AI: AI assistants, agentic coding/chat tools, model playgrounds, ML platforms"),
        (Category::Unclassified, "Unclassified: OS lock screen, generic login, local port, captive portal, or unclear purpose"),
    ];
    let evidence = episode_evidence(&[], current, label, redact_titles);
    let question = if is_native {
        "Which Category best fits this unknown desktop or CLI application?"
    } else {
        "Which site Category best fits this unknown site?"
    };
    let options: Vec<&str> = candidates.iter().map(|(_, desc)| *desc).collect();
    let probs = decider.decide(&evidence, question, &options);
    let (best_idx, &best_p) = probs.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    (best_p >= 0.35).then(|| (candidates[best_idx].0, best_p))
}

/// Tier 1: compares the state's embedding with each option's.
pub struct EmbeddingDecider<'m> {
    pub model: &'m StaticModel,
    /// Lower is more decisive; similarities are divided by it before the softmax.
    pub temperature: f32,
}

impl DecisionModel for EmbeddingDecider<'_> {
    fn decide(&self, state: &str, question: &str, options: &[&str]) -> Vec<f32> {
        if options.is_empty() {
            return Vec::new();
        }
        let combined = format!("{state} {question}");
        let state_vec = self.model.embed(&combined);
        let similarities: Vec<f32> = options.iter().map(|option| cosine(&state_vec, &self.model.embed(option))).collect();
        softmax(&similarities, self.temperature)
    }
}

/// Dot product of two unit vectors.
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub fn softmax(scores: &[f32], temperature: f32) -> Vec<f32> {
    if scores.is_empty() {
        return Vec::new();
    }
    let temp = temperature.max(1e-4);
    let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = scores.iter().map(|s| ((s - max) / temp).exp()).collect();
    let total: f32 = exps.iter().sum();
    exps.iter().map(|e| e / total).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softmax_sums_to_one_and_keeps_order() {
        let p = softmax(&[0.1, 0.5, 0.3], 0.1);
        assert!((p.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!(p[1] > p[2] && p[2] > p[0]);
    }

    #[test]
    fn url_shape_strips_ids_handles_and_query_secrets() {
        assert_eq!(url_shape("https://github.com/org/repo/pull/482?token=secret"), "github.com/org/repo/pull/*");
        assert_eq!(url_shape("https://www.google.com/search?q=rust+tokio+send&hl=en"), "google.com/search?q=*");
        assert_eq!(url_shape("https://medium.com/@alice/fixing-tokio-send-lifetime-errors-in-rust"), "medium.com/*/*");
    }

    #[test]
    fn semif_prompt_numbers_options_by_letter() {
        let prompt = format_semif_prompt("state", "which one?", &["first", "second"]);
        assert!(prompt.contains("A: first\nB: second"));
    }

    #[test]
    fn semif_system_prompt_matches_distil_job_description() {
        let raw = include_str!("../../../distil/dataset/job_description.json");
        let job: serde_json::Value = serde_json::from_str(raw).expect("valid job_description.json");
        assert_eq!(SEMIF_SYSTEM_PROMPT, job["task_description"].as_str().expect("task_description"));
    }
}
