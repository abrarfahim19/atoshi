//! Deterministic Behavioural Analytics (`TwinDigest`) and SLM-guided Personal
//! Reflection (`analyze_question`).
//!
//! Design principle: a 0.6B SLM excels at calibrated hypothesis selection over
//! structured evidence (SemIf `A`–`P`), while exact arithmetic belongs in Rust.
//! Every number shown to the user is computed deterministically from their
//! sealed `Record`s and `XBatch`es; the Decision Model routes ambiguous queries
//! and selects the calibrated behavioural diagnosis.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::decision::DecisionModel;
use crate::episode::EpisodeKind;
use crate::labels::{Activity, Category, ContentType, Intent};
use crate::store::{Record, Source};
use crate::twin::{Twin, View, confidence, site};
use crate::x::{Mirror, XBatch};

const BACKFILL_VISIT_SECS: f64 = 30.0;

/// Analytical lens chosen for a user's natural-language question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryLens {
    TimeWaste,
    Persona,
    Optimization,
    FocusRhythm,
    TopicsAndTaste,
    Overview,
}

impl QueryLens {
    pub const ALL: &[Self] = &[
        Self::TimeWaste,
        Self::Persona,
        Self::Optimization,
        Self::FocusRhythm,
        Self::TopicsAndTaste,
        Self::Overview,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::TimeWaste => "Time-Leak Audit",
            Self::Persona => "Behavioural Archetype",
            Self::Optimization => "Time-Investment Plan",
            Self::FocusRhythm => "Focus & Rhythm Analysis",
            Self::TopicsAndTaste => "Curiosity & Taste Map",
            Self::Overview => "Twin Executive Summary",
        }
    }

    fn option_description(self) -> &'static str {
        match self {
            Self::TimeWaste => "TimeWaste: questions about wasted time, distractions, doomscrolling, time sinks, procrastination, or compulsive checking",
            Self::Persona => "Persona: questions asking 'what type of person am I', 'who am I', identity, strengths, work style, or personality traits",
            Self::Optimization => "Optimization: questions asking how to invest time more efficiently, improve productivity, fix habits, or actionable advice",
            Self::FocusRhythm => "FocusRhythm: questions about focus stamina, attention span, breaks, best/peak hours of the day, or context switching",
            Self::TopicsAndTaste => "TopicsAndTaste: questions about topics, subjects, what the user reads/watches/studies, X/Twitter feed interests, or taste",
            Self::Overview => "Overview: general summary requests, how much time was tracked overall, or broad status questions",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceStat {
    pub name: String,
    pub category: Category,
    pub secs: f64,
    pub share: f64,
    pub episodes: usize,
    pub checks: usize,
    pub primary_intent: Option<Intent>,
}

#[derive(Debug, Clone)]
pub struct WindowStat {
    pub label: &'static str,
    pub attended_secs: f64,
    pub deep_secs: f64,
    pub waste_secs: f64,
}

#[derive(Debug, Clone)]
pub struct SwitchTrigger {
    pub from: String,
    pub to: String,
    pub count: usize,
}

/// Complete, exact arithmetic digest of a user's tracked history in one `View`.
#[derive(Debug, Clone)]
pub struct TwinDigest {
    pub view: View,
    pub total_attended_secs: f64,
    pub today_attended_secs: f64,
    pub deep_secs: f64,
    pub waste_secs: f64,
    pub live_episodes: usize,
    pub backfill_episodes: usize,
    pub active_days: usize,
    pub confidence: f64,
    pub focus_median_secs: f64,
    pub focus_longest_secs: f64,
    pub breaks_count: usize,
    pub checks_count: usize,
    pub top_checked_sites: Vec<(String, usize)>,
    pub keys_per_active_min: f64,
    pub avg_live_episode_secs: f64,
    pub categories: Vec<(Category, f64, f64)>,
    pub intents: Vec<(Intent, f64, f64)>,
    pub activities: Vec<(Activity, f64, f64)>,
    pub topics: Vec<(String, f64, f64)>,
    pub top_waste_sources: Vec<SourceStat>,
    pub top_deep_sources: Vec<SourceStat>,
    pub all_sources: Vec<SourceStat>,
    pub switch_triggers: Vec<SwitchTrigger>,
    pub windows: [WindowStat; 4],
    pub peak_focus_window: Option<&'static str>,
    pub peak_waste_window: Option<&'static str>,
    pub drift_rising: Option<(String, f64)>,
    pub x_viewable_posts: usize,
    pub x_skim_share: f64,
    pub x_top_topics: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatTurn {
    pub role: String,
    pub content: String,
    pub lens: Option<String>,
    pub diagnosis: Option<String>,
    pub evidence: Vec<String>,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AnalysisResponse {
    pub lens: QueryLens,
    pub style: &'static str,
    pub diagnosis: String,
    pub confidence_pct: u8,
    pub headline: String,
    pub slm_note: Option<String>,
    pub evidence: Vec<String>,
    pub actions: Vec<String>,
    pub visuals: Vec<Value>,
    pub follow_ups: Vec<String>,
}

impl AnalysisResponse {
    pub fn to_json(&self) -> Value {
        json!({
            "lens": self.lens.title(),
            "style": self.style,
            "diagnosis": self.diagnosis,
            "confidence_pct": self.confidence_pct,
            "headline": self.headline,
            "slm_note": self.slm_note,
            "evidence": self.evidence,
            "actions": self.actions,
            "visuals": self.visuals,
            "follow_ups": self.follow_ups,
        })
    }
}

impl TwinDigest {
    /// Computes deterministic behavioural metrics over `records` and `batches`.
    /// `local_hour` maps a timestamp to local `0..=23` without pulling OS crates into `core`.
    pub fn build(
        records: &[Record],
        batches: &[XBatch],
        now: SystemTime,
        view: View,
        local_hour: &dyn Fn(SystemTime) -> u8,
    ) -> Self {
        let max_age = match view {
            View::Now => Some(Duration::from_secs(28 * 86_400)),
            View::LongTerm => None,
        };
        let in_view: Vec<&Record> = records
            .iter()
            .filter(|r| {
                let age = now.duration_since(r.episode.start).unwrap_or_default();
                max_age.is_none_or(|w| age <= w)
            })
            .collect();

        let twin = Twin::build(records, now, view);
        let checks_map: HashMap<String, usize> = twin.checks.sites.iter().cloned().collect();

        let mut total_attended_secs = 0.0;
        let mut today_attended_secs = 0.0;
        let mut deep_secs = 0.0;
        let mut waste_secs = 0.0;
        let mut live_episodes = 0usize;
        let mut backfill_episodes = 0usize;
        let mut live_attended_secs = 0.0;
        let mut total_keys = 0u64;
        let mut days_seen: BTreeSet<u64> = BTreeSet::new();

        let mut cat_raw: BTreeMap<Category, f64> = BTreeMap::new();
        let mut int_raw: BTreeMap<Intent, f64> = BTreeMap::new();
        let mut act_raw: BTreeMap<Activity, f64> = BTreeMap::new();
        let mut topic_raw: HashMap<String, f64> = HashMap::new();

        // source_name -> (category, total_secs, waste_secs, deep_secs, episodes, intent_counts)
        let mut sources: HashMap<String, (Category, f64, f64, f64, usize, BTreeMap<Intent, f64>)> = HashMap::new();

        let mut windows = [
            WindowStat { label: "Morning (06–12)", attended_secs: 0.0, deep_secs: 0.0, waste_secs: 0.0 },
            WindowStat { label: "Afternoon (12–18)", attended_secs: 0.0, deep_secs: 0.0, waste_secs: 0.0 },
            WindowStat { label: "Evening (18–24)", attended_secs: 0.0, deep_secs: 0.0, waste_secs: 0.0 },
            WindowStat { label: "Late Night (00–06)", attended_secs: 0.0, deep_secs: 0.0, waste_secs: 0.0 },
        ];

        for r in &in_view {
            if matches!(r.episode.kind, EpisodeKind::Break) {
                continue;
            }
            let secs = record_secs(r);
            if secs <= 0.0 {
                continue;
            }
            total_attended_secs += secs;
            let age = now.duration_since(r.episode.start).unwrap_or_default();
            if age <= Duration::from_secs(86_400) {
                today_attended_secs += secs;
            }
            if let Ok(epoch) = r.episode.start.duration_since(SystemTime::UNIX_EPOCH) {
                days_seen.insert(epoch.as_secs() / 86_400);
            }
            match r.source {
                Source::Live => {
                    live_episodes += 1;
                    live_attended_secs += secs;
                    total_keys = total_keys.saturating_add(r.episode.metrics.keys);
                }
                Source::Backfill => backfill_episodes += 1,
            }

            let is_waste = is_waste_record(r, secs);
            let is_deep = !is_waste && is_deep_record(r, secs);
            if is_waste {
                waste_secs += secs;
            } else if is_deep {
                deep_secs += secs;
            }

            *cat_raw.entry(r.label.category).or_default() += secs;
            if r.label.category != Category::Private
                && let Some(intent) = r.intent
            {
                *int_raw.entry(intent).or_default() += secs;
            }
            if let Some(act) = r.label.activity {
                *act_raw.entry(act).or_default() += secs;
            }
            if r.label.category != Category::Private
                && let Some(tp) = &r.topic
            {
                let leaf = tp.rsplit('/').next().unwrap_or(tp).to_string();
                *topic_raw.entry(leaf).or_default() += secs;
            }

            if r.label.category != Category::Private {
                let src_name = site(r);
                if !src_name.is_empty() {
                    let entry = sources
                        .entry(src_name)
                        .or_insert_with(|| (r.label.category, 0.0, 0.0, 0.0, 0, BTreeMap::new()));
                    entry.1 += secs;
                    if is_waste {
                        entry.2 += secs;
                    }
                    if is_deep {
                        entry.3 += secs;
                    }
                    entry.4 += 1;
                    if let Some(intent) = r.intent {
                        *entry.5.entry(intent).or_default() += secs;
                    }
                }
            }

            let w_idx = match local_hour(r.episode.start) {
                6..=11 => 0,
                12..=17 => 1,
                18..=23 => 2,
                _ => 3,
            };
            windows[w_idx].attended_secs += secs;
            if is_deep {
                windows[w_idx].deep_secs += secs;
            }
            if is_waste {
                windows[w_idx].waste_secs += secs;
            }
        }

        // Detect focus-breaking transitions: Deep/Work Episode -> Waste Episode within 60s.
        let mut live_sorted: Vec<&Record> = in_view.iter().copied().filter(|r| r.source == Source::Live).collect();
        live_sorted.sort_by_key(|r| r.episode.start);
        let mut switches: HashMap<(String, String), usize> = HashMap::new();
        for pair in live_sorted.windows(2) {
            let (prev, next) = (pair[0], pair[1]);
            if matches!(prev.episode.kind, EpisodeKind::Break) || matches!(next.episode.kind, EpisodeKind::Break) {
                continue;
            }
            let gap = next.episode.start.duration_since(prev.episode.end).unwrap_or_default();
            if gap <= Duration::from_secs(60)
                && is_deep_record(prev, record_secs(prev))
                && is_waste_record(next, record_secs(next))
                && prev.label.category != Category::Private
                && next.label.category != Category::Private
            {
                let from_name = site(prev);
                let to_name = site(next);
                if from_name != to_name {
                    *switches.entry((from_name, to_name)).or_default() += 1;
                }
            }
        }
        let mut switch_triggers: Vec<SwitchTrigger> = switches
            .into_iter()
            .map(|((from, to), count)| SwitchTrigger { from, to, count })
            .collect();
        switch_triggers.sort_by(|a, b| b.count.cmp(&a.count).then(a.to.cmp(&b.to)));
        switch_triggers.truncate(4);

        let denom = total_attended_secs.max(1.0);
        let mut all_sources = Vec::new();
        let mut top_waste_sources = Vec::new();
        let mut top_deep_sources = Vec::new();

        for (name, (category, total_s, waste_s, deep_s, episodes, intents_map)) in sources {
            let primary_intent = intents_map
                .into_iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            let checks = checks_map.get(&name).copied().unwrap_or(0);
            all_sources.push(SourceStat {
                name: name.clone(),
                category,
                secs: total_s,
                share: total_s / denom,
                episodes,
                checks,
                primary_intent,
            });
            let is_genuine_sink = waste_s > 0.0
                && (waste_s >= deep_s * 0.25
                    || matches!(category, Category::Social | Category::Entertainment | Category::Shopping));
            if is_genuine_sink {
                top_waste_sources.push(SourceStat {
                    name: name.clone(),
                    category,
                    secs: waste_s,
                    share: waste_s / denom,
                    episodes,
                    checks,
                    primary_intent,
                });
            }
            if deep_s > 0.0 {
                top_deep_sources.push(SourceStat {
                    name,
                    category,
                    secs: deep_s,
                    share: deep_s / denom,
                    episodes,
                    checks,
                    primary_intent,
                });
            }
        }

        all_sources.sort_by(|a, b| b.secs.total_cmp(&a.secs));
        top_waste_sources.sort_by(|a, b| {
            let score_a = a.secs + (a.checks.min(10) as f64 * 10.0);
            let score_b = b.secs + (b.checks.min(10) as f64 * 10.0);
            score_b.total_cmp(&score_a)
        });
        top_waste_sources.truncate(5);
        top_deep_sources.sort_by(|a, b| b.secs.total_cmp(&a.secs));
        top_deep_sources.truncate(5);

        let ranked_map = |entries: Vec<(String, f64)>| -> Vec<(String, f64, f64)> {
            let sum: f64 = entries.iter().map(|(_, s)| *s).sum::<f64>().max(1.0);
            let mut out: Vec<(String, f64, f64)> = entries.into_iter().map(|(k, s)| (k, s, s / sum)).collect();
            out.sort_by(|a, b| b.1.total_cmp(&a.1));
            out
        };

        let mut categories: Vec<(Category, f64, f64)> =
            cat_raw.into_iter().map(|(c, s)| (c, s, s / denom)).collect();
        categories.sort_by(|a, b| b.1.total_cmp(&a.1));

        let int_sum: f64 = int_raw.values().sum::<f64>().max(1.0);
        let mut intents: Vec<(Intent, f64, f64)> =
            int_raw.into_iter().map(|(i, s)| (i, s, s / int_sum)).collect();
        intents.sort_by(|a, b| b.1.total_cmp(&a.1));

        let act_sum: f64 = act_raw.values().sum::<f64>().max(1.0);
        let mut activities: Vec<(Activity, f64, f64)> =
            act_raw.into_iter().map(|(a, s)| (a, s, s / act_sum)).collect();
        activities.sort_by(|a, b| b.1.total_cmp(&a.1));

        let mut topics = ranked_map(topic_raw.into_iter().collect());
        topics.truncate(8);

        let peak_focus_window = windows
            .iter()
            .filter(|w| w.deep_secs >= 60.0)
            .max_by(|a, b| a.deep_secs.total_cmp(&b.deep_secs))
            .map(|w| w.label);
        let peak_waste_window = windows
            .iter()
            .filter(|w| w.waste_secs >= 30.0)
            .max_by(|a, b| a.waste_secs.total_cmp(&b.waste_secs))
            .map(|w| w.label);

        // Compute recent drift (Now vs LongTerm) when history spans past 7 days.
        let long_twin = Twin::build(records, now, View::LongTerm);
        let now_twin = Twin::build(records, now, View::Now);
        let long_cat: HashMap<Category, f64> = long_twin.category_shares.into_iter().collect();
        let drift_rising = now_twin
            .category_shares
            .iter()
            .filter(|(c, _)| *c != Category::Private && *c != Category::Unclassified)
            .filter_map(|(c, now_s)| {
                let delta = *now_s - long_cat.get(c).copied().unwrap_or(0.0);
                (delta >= 0.06).then(|| (c.name().to_string(), delta))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));

        let mirror = Mirror::build(batches, now, view);
        let x_top_topics = mirror
            .facet("Topics")
            .map(|f| f.children.iter().take(4).map(|n| n.name.clone()).collect())
            .unwrap_or_default();

        let keys_per_active_min = if live_attended_secs >= 30.0 {
            (total_keys as f64) / (live_attended_secs / 60.0)
        } else {
            0.0
        };
        let avg_live_episode_secs = if live_episodes > 0 {
            live_attended_secs / (live_episodes as f64)
        } else {
            0.0
        };

        Self {
            view,
            total_attended_secs,
            today_attended_secs,
            deep_secs,
            waste_secs,
            live_episodes,
            backfill_episodes,
            active_days: days_seen.len(),
            confidence: confidence((live_episodes + backfill_episodes / 3) as f64),
            focus_median_secs: twin.focus.median_run,
            focus_longest_secs: twin.focus.longest_run,
            breaks_count: twin.focus.breaks,
            checks_count: twin.checks.count,
            top_checked_sites: twin.checks.sites.into_iter().take(4).collect(),
            keys_per_active_min,
            avg_live_episode_secs,
            categories,
            intents,
            activities,
            topics,
            top_waste_sources,
            top_deep_sources,
            all_sources,
            switch_triggers,
            windows,
            peak_focus_window,
            peak_waste_window,
            drift_rising,
            x_viewable_posts: mirror.viewable_posts.round() as usize,
            x_skim_share: mirror.skim_share,
            x_top_topics,
        }
    }

    /// Compact summary JSON embedded in `window.ATOSHI.digest` for the Ask Twin sidebar.
    pub fn summary_json(&self) -> Value {
        json!({
            "total_time": fmt_dur(self.total_attended_secs),
            "today_time": fmt_dur(self.today_attended_secs),
            "deep_share_pct": pct(self.deep_secs, self.total_attended_secs),
            "waste_share_pct": pct(self.waste_secs, self.total_attended_secs),
            "episodes": self.live_episodes + self.backfill_episodes,
            "active_days": self.active_days,
            "confidence_pct": (self.confidence * 100.0).round() as u8,
            "focus_median": fmt_dur(self.focus_median_secs),
            "focus_longest": fmt_dur(self.focus_longest_secs),
            "checks": self.checks_count,
            "top_leak": self.top_waste_sources.first().map(|s| format!("{} ({})", s.name, fmt_dur(s.secs))),
            "peak_focus": self.peak_focus_window,
        })
    }

    /// Structured, compact evidence string fed to the SemIf Decision Model (`A`–`P`).
    pub fn evidence_string(&self) -> String {
        let cats: Vec<String> = self
            .categories
            .iter()
            .filter(|(c, _, _)| *c != Category::Private)
            .take(4)
            .map(|(c, s, sh)| format!("{}={:.0}%({})", c.name(), sh * 100.0, fmt_dur(*s)))
            .collect();
        let ints: Vec<String> = self
            .intents
            .iter()
            .take(4)
            .map(|(i, _, sh)| format!("{}={:.0}%", i.name(), sh * 100.0))
            .collect();
        let leaks: Vec<String> = self
            .top_waste_sources
            .iter()
            .take(3)
            .map(|s| format!("{}({} checks={})", s.name, fmt_dur(s.secs), s.checks))
            .collect();
        let topics: Vec<String> = self
            .topics
            .iter()
            .take(4)
            .map(|(t, _, sh)| format!("{t}={:.0}%", sh * 100.0))
            .collect();
        format!(
            "total={} deep={:.0}% waste={:.0}% episodes={} focus_median={} focus_max={} checks={} keys_per_min={:.0} cats=[{}] intents=[{}] leaks=[{}] topics=[{}] peak_focus={} peak_leak={}",
            fmt_dur(self.total_attended_secs),
            pct_f64(self.deep_secs, self.total_attended_secs),
            pct_f64(self.waste_secs, self.total_attended_secs),
            self.live_episodes + self.backfill_episodes,
            fmt_dur(self.focus_median_secs),
            fmt_dur(self.focus_longest_secs),
            self.checks_count,
            self.keys_per_active_min,
            cats.join(", "),
            ints.join(", "),
            leaks.join(", "),
            topics.join(", "),
            self.peak_focus_window.unwrap_or("none"),
            self.peak_waste_window.unwrap_or("none"),
        )
    }

    /// Privacy-scrubbed, structured behavioural dossier passed to an optional user-configured
    /// External Analyst (Gemini / Claude / ChatGPT). Excludes `Category::Private` and raw inputs.
    pub fn llm_context_block(&self) -> String {
        let mut out = String::with_capacity(1400);
        let scope = match self.view {
            View::Now => "Now (last 28 days)",
            View::LongTerm => "Long-term (all history)",
        };
        out.push_str(&format!(
            "WINDOW: {scope}\nTOTAL_ATTENDED: {} (today: {}, episodes: {}, active_days: {}, evidence_confidence: {:.0}%)\n",
            fmt_dur(self.total_attended_secs),
            fmt_dur(self.today_attended_secs),
            self.live_episodes + self.backfill_episodes,
            self.active_days.max(1),
            self.confidence * 100.0
        ));
        out.push_str(&format!(
            "ALLOCATION: deep_intentional={} ({}%), passive_drift={} ({}%)\n",
            fmt_dur(self.deep_secs),
            pct(self.deep_secs, self.total_attended_secs),
            fmt_dur(self.waste_secs),
            pct(self.waste_secs, self.total_attended_secs),
        ));
        out.push_str(&format!(
            "FOCUS_STAMINA: median_run={}, longest_run={}, avg_episode={}, breaks={}, quick_under_30s_rechecks={}, typing_rate={:.0}_keys_per_min\n",
            fmt_dur(self.focus_median_secs),
            fmt_dur(self.focus_longest_secs),
            fmt_dur(self.avg_live_episode_secs),
            self.breaks_count,
            self.checks_count,
            self.keys_per_active_min
        ));

        let cats: Vec<String> = self
            .categories
            .iter()
            .filter(|(c, _, _)| *c != Category::Private)
            .take(6)
            .map(|(c, s, sh)| format!("{} {} ({:.0}%)", c.name(), fmt_dur(*s), sh * 100.0))
            .collect();
        if !cats.is_empty() {
            out.push_str(&format!("CATEGORIES: {}\n", cats.join(" | ")));
        }

        let ints: Vec<String> = self
            .intents
            .iter()
            .take(6)
            .map(|(i, s, sh)| format!("{} {} ({:.0}%)", i.name(), fmt_dur(*s), sh * 100.0))
            .collect();
        if !ints.is_empty() {
            out.push_str(&format!("TASK_INTENTS: {}\n", ints.join(" | ")));
        }

        let anchors: Vec<String> = self
            .top_deep_sources
            .iter()
            .take(5)
            .map(|s| format!("{} {} ({:.0}%, {} eps)", s.name, fmt_dur(s.secs), s.share * 100.0, s.episodes))
            .collect();
        if !anchors.is_empty() {
            out.push_str(&format!("TOP_DEEP_ANCHORS: {}\n", anchors.join(" | ")));
        }

        let sinks: Vec<String> = self
            .top_waste_sources
            .iter()
            .take(5)
            .map(|s| {
                format!(
                    "{} {} ({:.0}%, {} eps, {} checks)",
                    s.name,
                    fmt_dur(s.secs),
                    s.share * 100.0,
                    s.episodes,
                    s.checks
                )
            })
            .collect();
        if !sinks.is_empty() {
            out.push_str(&format!("TOP_TIME_SINKS: {}\n", sinks.join(" | ")));
        }

        if !self.top_checked_sites.is_empty() {
            let chk: Vec<String> = self.top_checked_sites.iter().map(|(n, c)| format!("{n} ({c}x)")).collect();
            out.push_str(&format!("TOP_RECHECKED_PLACES: {}\n", chk.join(", ")));
        }

        if !self.switch_triggers.is_empty() {
            let sw: Vec<String> = self
                .switch_triggers
                .iter()
                .map(|t| format!("{} -> {} ({}x)", t.from, t.to, t.count))
                .collect();
            out.push_str(&format!("FOCUS_BREAK_REFLEXES: {}\n", sw.join(" | ")));
        }

        let wins: Vec<String> = self
            .windows
            .iter()
            .filter(|w| w.attended_secs >= 15.0)
            .map(|w| {
                format!(
                    "{}: {} ({}% deep, {}% drift)",
                    w.label,
                    fmt_dur(w.attended_secs),
                    pct(w.deep_secs, w.attended_secs),
                    pct(w.waste_secs, w.attended_secs)
                )
            })
            .collect();
        if !wins.is_empty() {
            out.push_str(&format!(
                "DAILY_RHYTHM: {} (peak_focus={}, peak_leak={})\n",
                wins.join(" | "),
                self.peak_focus_window.unwrap_or("none"),
                self.peak_waste_window.unwrap_or("none")
            ));
        }

        if !self.topics.is_empty() {
            let tops: Vec<String> = self
                .topics
                .iter()
                .take(6)
                .map(|(t, s, sh)| format!("{t} {} ({:.0}%)", fmt_dur(*s), sh * 100.0))
                .collect();
            out.push_str(&format!("TOP_TOPICS: {}\n", tops.join(" | ")));
        }

        if self.x_viewable_posts > 0 {
            out.push_str(&format!(
                "X_MIRROR: viewable_posts={}, skim_share={:.0}%, top_x_topics=[{}]\n",
                self.x_viewable_posts,
                self.x_skim_share * 100.0,
                self.x_top_topics.join(", ")
            ));
        }
        out
    }

    /// Deterministic inline visualization widgets tailored to `lens` and the user's real numbers.
    pub fn build_visuals(&self, lens: QueryLens) -> Vec<Value> {
        if self.total_attended_secs < 5.0 {
            return Vec::new();
        }
        let deep_pct = pct(self.deep_secs, self.total_attended_secs);
        let waste_pct = pct(self.waste_secs, self.total_attended_secs);
        let neutral_pct = 100u64.saturating_sub(deep_pct.saturating_add(waste_pct));
        let neutral_secs = (self.total_attended_secs - self.deep_secs - self.waste_secs).max(0.0);

        let kpi_strip = json!({
            "type": "kpi_strip",
            "items": [
                { "label": "Tracked", "value": fmt_dur(self.total_attended_secs), "sub": format!("{} episodes", self.live_episodes + self.backfill_episodes), "tone": "accent" },
                { "label": "Deep Focus", "value": format!("{deep_pct}%"), "raw_num": deep_pct, "suffix": "%", "sub": fmt_dur(self.deep_secs), "tone": "cool" },
                { "label": "Passive Drift", "value": format!("{waste_pct}%"), "raw_num": waste_pct, "suffix": "%", "sub": fmt_dur(self.waste_secs), "tone": if waste_pct >= 15 { "warm" } else { "muted" } },
                { "label": "Peak Run", "value": fmt_dur(self.focus_longest_secs), "sub": format!("median {}", fmt_dur(self.focus_median_secs)), "tone": "accent" },
            ]
        });

        let split_donut = json!({
            "type": "donut",
            "title": "Attention Split",
            "center_value": format!("{deep_pct}%"),
            "center_num": deep_pct,
            "center_suffix": "%",
            "center_label": "deep work",
            "segments": [
                { "label": "Deep / Intentional", "pct": deep_pct, "detail": fmt_dur(self.deep_secs), "tone": "accent" },
                { "label": "Passive Drift", "pct": waste_pct, "detail": fmt_dur(self.waste_secs), "tone": "warm" },
                { "label": "Neutral / Utility", "pct": neutral_pct, "detail": fmt_dur(neutral_secs), "tone": "cool" },
            ]
        });

        let sinks_bars = if !self.top_waste_sources.is_empty() {
            let max_s = self.top_waste_sources.iter().map(|s| s.secs).fold(1.0_f64, f64::max);
            Some(json!({
                "type": "bars",
                "title": "Top Time Sinks",
                "items": self.top_waste_sources.iter().take(4).map(|s| json!({
                    "label": s.name,
                    "pct": ((s.secs / max_s) * 100.0).round().clamp(6.0, 100.0) as u64,
                    "value_label": fmt_dur(s.secs),
                    "meta": format!("{}% total{}", pct(s.secs, self.total_attended_secs), if s.checks > 0 { format!(" · {} checks", s.checks) } else { String::new() }),
                    "tone": "warm",
                })).collect::<Vec<_>>()
            }))
        } else if !self.top_checked_sites.is_empty() {
            let max_c = self.top_checked_sites.iter().map(|(_, c)| *c as f64).fold(1.0_f64, f64::max);
            Some(json!({
                "type": "bars",
                "title": "Most Frequently Re-Checked (<30s)",
                "items": self.top_checked_sites.iter().take(4).map(|(name, c)| json!({
                    "label": name,
                    "pct": ((*c as f64 / max_c) * 100.0).round().clamp(8.0, 100.0) as u64,
                    "value_label": format!("{c}×"),
                    "meta": "quick return",
                    "tone": "cool",
                })).collect::<Vec<_>>()
            }))
        } else {
            None
        };

        let anchors_bars = if !self.top_deep_sources.is_empty() {
            let max_s = self.top_deep_sources.iter().map(|s| s.secs).fold(1.0_f64, f64::max);
            Some(json!({
                "type": "bars",
                "title": "Primary Craft Anchors",
                "items": self.top_deep_sources.iter().take(4).map(|s| json!({
                    "label": s.name,
                    "pct": ((s.secs / max_s) * 100.0).round().clamp(6.0, 100.0) as u64,
                    "value_label": fmt_dur(s.secs),
                    "meta": format!("{}% · {} eps", pct(s.secs, self.total_attended_secs), s.episodes),
                    "tone": "accent",
                })).collect::<Vec<_>>()
            }))
        } else {
            None
        };

        let cat_bars = {
            let visible: Vec<_> = self
                .categories
                .iter()
                .filter(|(c, _, _)| *c != Category::Private)
                .take(5)
                .collect();
            if !visible.is_empty() {
                let max_s = visible.iter().map(|(_, s, _)| *s).fold(1.0_f64, f64::max);
                Some(json!({
                    "type": "bars",
                    "title": "Category Breakdown",
                    "items": visible.iter().map(|(c, s, sh)| json!({
                        "label": c.name(),
                        "pct": ((*s / max_s) * 100.0).round().clamp(6.0, 100.0) as u64,
                        "value_label": format!("{:.0}%", sh * 100.0),
                        "meta": fmt_dur(*s),
                        "tone": if matches!(c, Category::Social | Category::Entertainment | Category::Shopping) { "warm" } else { "accent" },
                    })).collect::<Vec<_>>()
                }))
            } else {
                None
            }
        };

        let topic_bars = if !self.topics.is_empty() {
            let max_s = self.topics.iter().map(|(_, s, _)| *s).fold(1.0_f64, f64::max);
            Some(json!({
                "type": "bars",
                "title": "Topic Gravity",
                "items": self.topics.iter().take(5).map(|(t, s, sh)| json!({
                    "label": t,
                    "pct": ((*s / max_s) * 100.0).round().clamp(8.0, 100.0) as u64,
                    "value_label": fmt_dur(*s),
                    "meta": format!("{:.0}%", sh * 100.0),
                    "tone": "accent",
                })).collect::<Vec<_>>()
            }))
        } else {
            None
        };

        let rhythm_chart = {
            let max_w = self.windows.iter().map(|w| w.attended_secs).fold(1.0_f64, f64::max);
            let shorts = ["06–12", "12–18", "18–24", "00–06"];
            let names = ["Morning", "Afternoon", "Evening", "Late Night"];
            json!({
                "type": "rhythm",
                "title": "24h Focus vs. Drift Rhythm",
                "windows": self.windows.iter().enumerate().map(|(idx, w)| {
                    let total_h = if w.attended_secs > 0.0 {
                        ((w.attended_secs / max_w) * 100.0).round().clamp(10.0, 100.0) as u64
                    } else {
                        0
                    };
                    let w_deep_share = pct(w.deep_secs, w.attended_secs);
                    let w_waste_share = pct(w.waste_secs, w.attended_secs);
                    json!({
                        "label": names[idx],
                        "short": shorts[idx],
                        "height_pct": total_h,
                        "deep_pct": w_deep_share,
                        "waste_pct": w_waste_share,
                        "total_label": fmt_dur(w.attended_secs),
                        "is_peak_focus": self.peak_focus_window == Some(w.label),
                        "is_peak_waste": self.peak_waste_window == Some(w.label),
                    })
                }).collect::<Vec<_>>()
            })
        };

        let focus_gauge = {
            let ratio = if self.focus_longest_secs > 0.0 {
                ((self.focus_median_secs / self.focus_longest_secs) * 100.0).round().clamp(4.0, 100.0) as u64
            } else {
                0
            };
            json!({
                "type": "gauge",
                "title": "Focus Stamina · Median vs. Proven Peak",
                "left_label": "Median Run",
                "left_value": fmt_dur(self.focus_median_secs),
                "right_label": "Best Run",
                "right_value": fmt_dur(self.focus_longest_secs),
                "fill_pct": ratio,
                "note": format!("{} breaks · {} quick <30s checks · {:.0} keys/min", self.breaks_count, self.checks_count, self.keys_per_active_min),
            })
        };

        let mut visuals = Vec::new();
        match lens {
            QueryLens::TimeWaste => {
                visuals.push(kpi_strip);
                visuals.push(split_donut);
                if let Some(b) = sinks_bars {
                    visuals.push(b);
                }
            }
            QueryLens::Persona => {
                visuals.push(split_donut);
                if let Some(b) = anchors_bars {
                    visuals.push(b);
                } else if let Some(b) = cat_bars {
                    visuals.push(b);
                }
                visuals.push(focus_gauge);
            }
            QueryLens::Optimization => {
                visuals.push(focus_gauge);
                visuals.push(rhythm_chart);
                if let Some(b) = sinks_bars {
                    visuals.push(b);
                }
            }
            QueryLens::FocusRhythm => {
                visuals.push(rhythm_chart);
                visuals.push(focus_gauge);
            }
            QueryLens::TopicsAndTaste => {
                if let Some(b) = topic_bars {
                    visuals.push(b);
                }
                if let Some(b) = cat_bars {
                    visuals.push(b);
                }
                if self.x_viewable_posts > 0 {
                    let engaged_pct = ((1.0 - self.x_skim_share) * 100.0).round().clamp(0.0, 100.0) as u64;
                    let skimmed_pct = 100u64.saturating_sub(engaged_pct);
                    visuals.push(json!({
                        "type": "donut",
                        "title": "X Mirror Reading Depth",
                        "center_value": format!("{engaged_pct}%"),
                        "center_num": engaged_pct,
                        "center_suffix": "%",
                        "center_label": "held view",
                        "segments": [
                            { "label": "Held View", "pct": engaged_pct, "detail": format!("{} posts", self.x_viewable_posts), "tone": "accent" },
                            { "label": "Skimmed (<1s)", "pct": skimmed_pct, "detail": format!("{skimmed_pct}%"), "tone": "warm" },
                        ]
                    }));
                }
            }
            QueryLens::Overview => {
                visuals.push(kpi_strip);
                visuals.push(split_donut);
                if let Some(b) = cat_bars {
                    visuals.push(b);
                }
            }
        }
        visuals
    }

    /// Context-aware follow-up prompt suggestions grounded in the user's real entities.
    pub fn suggest_follow_ups(&self, lens: QueryLens) -> Vec<String> {
        if self.total_attended_secs < 5.0 {
            return Vec::new();
        }
        let sink = self.top_waste_sources.first().map(|s| s.name.clone());
        let anchor = self.top_deep_sources.first().map(|s| s.name.clone());
        let mut out = Vec::new();
        match lens {
            QueryLens::TimeWaste => {
                if let Some(s) = sink {
                    out.push(format!("How do I cut down my `{s}` drift concretely?"));
                } else {
                    out.push("How can I reduce my rapid app-switching checks?".into());
                }
                out.push("Which hours of the day am I most focused vs distracted?".into());
            }
            QueryLens::Persona => {
                out.push("What is my biggest blind spot and how do I fix it?".into());
                if let Some(a) = anchor {
                    out.push(format!("How does my time on `{a}` compare to everything else?"));
                }
            }
            QueryLens::Optimization => {
                out.push("Build me a daily focus block schedule from my peak hours".into());
                out.push("Where exactly am I losing the most attention right now?".into());
            }
            QueryLens::FocusRhythm => {
                out.push("How can I stretch my median focus run closer to my peak?".into());
                out.push("What triggers my focus breaks?".into());
            }
            QueryLens::TopicsAndTaste => {
                out.push("What type of person do these topics say I am?".into());
                out.push("How much of my reading is deep vs passive skimming?".into());
            }
            QueryLens::Overview => {
                out.push("Where do I usually waste my time on?".into());
                out.push("What can I do to invest my time more efficiently?".into());
            }
        }
        out.truncate(3);
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialogueAct {
    MemoryRecall,
    ConciseRecap,
    ConstraintPivot,
    TargetedFollowUp,
    Greeting,
    Ack,
    Help,
    Challenge,
    DrillDown,
    EntityLookup,
    OffTopic,
    Report,
}

/// Returns true when the user's message is a pure conversational/meta turn
/// (greeting, thanks, conversation recall, concise recap) where attaching
/// dashboard charts would feel noisy rather than helpful.
pub fn is_conversational_meta(question: &str, history: &[ChatTurn]) -> bool {
    let norm = normalize_utterance(question);
    is_memory_recall_query(&norm)
        || is_greeting_utterance(&norm)
        || is_ack_utterance(&norm)
        || (!history.is_empty() && is_concise_recap_query(&norm))
}

/// Evaluates a user's question against `TwinDigest` using the calibrated `DecisionModel`
/// for dialogue-act classification, query routing, and behavioural hypothesis scoring,
/// returning a deterministic, natural, non-BS personalized answer.
pub fn analyze_question(decider: &dyn DecisionModel, digest: &TwinDigest, question: &str) -> AnalysisResponse {
    analyze_question_with_history(decider, digest, question, &[])
}

/// Multi-turn variant of `analyze_question` that tracks the full conversation
/// (prompt recall like "what was my second prompt?", targeted follow-ups on specific
/// points `#1`/`#2` or metrics from the previous answer, personal constraint pivots,
/// concise recaps, pushback verification, and natural smalltalk) while keeping every
/// quantitative claim 100% deterministic and grounded in `TwinDigest`.
pub fn analyze_question_with_history(
    decider: &dyn DecisionModel,
    digest: &TwinDigest,
    question: &str,
    history: &[ChatTurn],
) -> AnalysisResponse {
    let q_trimmed = question.trim();
    let prev_lens = last_lens_from_history(history);
    let act = classify_dialogue_act(decider, digest, q_trimmed, history, prev_lens);

    match act {
        DialogueAct::MemoryRecall => return build_memory_recall_response(digest, q_trimmed, history),
        DialogueAct::ConciseRecap => return build_concise_recap_response(digest, history, prev_lens),
        DialogueAct::Greeting => return build_greeting_response(digest, history),
        DialogueAct::Ack => return build_ack_response(digest, prev_lens),
        DialogueAct::Help => return build_help_response(digest),
        DialogueAct::OffTopic => return build_offtopic_response(digest),
        _ => {}
    }

    let follow_up_context = build_follow_up_context(history, q_trimmed);
    let lens = route_question_with_history(decider, q_trimmed, prev_lens);

    if digest.total_attended_secs < 5.0 {
        return AnalysisResponse {
            lens,
            style: "chat",
            diagnosis: "Awaiting Tracked Episodes".into(),
            confidence_pct: 0,
            headline: "I don't have enough tracked activity yet to give you a real data-backed answer."
                .into(),
            slm_note: None,
            evidence: vec![
                "0m of active attended history is currently in view (or matching classes are toggled off in Settings)."
                    .into(),
                "Use your Mac normally for 10–15 minutes or run History Backfill in the Brave extension, then ask again.".into(),
            ],
            actions: vec![
                "Check that Atoshi is unpaused in the menu bar and the classes you want tracked are enabled in Settings.".into(),
            ],
            visuals: Vec::new(),
            follow_ups: vec!["What can you analyze once data is tracked?".into()],
        };
    }

    match act {
        DialogueAct::ConstraintPivot => {
            return build_constraint_pivot_response(digest, q_trimmed, history, prev_lens);
        }
        DialogueAct::TargetedFollowUp => {
            if let Some(resp) = build_targeted_followup_response(digest, q_trimmed, history, prev_lens) {
                return resp;
            }
        }
        DialogueAct::Challenge => return build_challenge_response(digest, prev_lens),
        DialogueAct::DrillDown => {
            return build_drilldown_response(digest, prev_lens.unwrap_or(lens));
        }
        DialogueAct::EntityLookup => {
            if let Some(resp) = build_entity_lookup_response(digest, q_trimmed) {
                return resp;
            }
        }
        _ => {}
    }

    let combined_for_spotlight = if let Some(ctx) = &follow_up_context {
        format!("{q_trimmed} {ctx}")
    } else {
        q_trimmed.to_string()
    };
    let mut spotlight = find_entity_spotlight(digest, q_trimmed)
        .or_else(|| find_entity_spotlight(digest, &combined_for_spotlight));
    let mut response = match lens {
        QueryLens::TimeWaste => build_waste_response(decider, digest),
        QueryLens::Persona => build_persona_response(decider, digest),
        QueryLens::Optimization => build_optimization_response(decider, digest),
        QueryLens::FocusRhythm => build_rhythm_response(decider, digest),
        QueryLens::TopicsAndTaste => build_taste_response(decider, digest),
        QueryLens::Overview => build_overview_response(decider, digest),
    };
    let slm_q = if let Some(ctx) = &follow_up_context {
        format!("{q_trimmed} [prior context: {ctx}]")
    } else {
        q_trimmed.to_string()
    };
    response.slm_note = select_slm_takeaway(decider, digest, lens, &slm_q);
    response.visuals = digest.build_visuals(lens);
    response.follow_ups = digest.suggest_follow_ups(lens);

    if let Some(spot) = spotlight.take() {
        response.evidence.insert(0, spot);
    }
    if digest.confidence < 0.45 {
        response.evidence.push(format!(
            "Sample size note: based on {} across {} episodes ({:.0}% evidence confidence) — patterns sharpen further after ~1–2 hours of live use.",
            fmt_dur(digest.total_attended_secs),
            digest.live_episodes + digest.backfill_episodes,
            digest.confidence * 100.0
        ));
    }
    response
}

fn normalize_utterance(s: &str) -> String {
    s.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c.is_ascii_whitespace() || c == '\'' || c == '#' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_greeting_utterance(norm: &str) -> bool {
    const GREETINGS: &[&str] = &[
        "hi", "hey", "hello", "yo", "sup", "hiya", "hola", "salam", "howdy",
        "hi there", "hey there", "hello there", "good morning", "good afternoon",
        "good evening", "how are you", "how r u", "whats up", "what's up", "what is up",
    ];
    let words: Vec<&str> = norm.split_whitespace().collect();
    GREETINGS.contains(&norm)
        || (words.len() <= 3 && words.first().is_some_and(|w| matches!(*w, "hi" | "hey" | "hello" | "yo" | "sup")))
}

fn is_ack_utterance(norm: &str) -> bool {
    const ACKS: &[&str] = &[
        "ok", "okay", "k", "kk", "cool", "nice", "great", "awesome", "sweet", "alright",
        "thanks", "thank you", "thx", "ty", "got it", "makes sense", "sounds good",
        "understood", "fair enough", "good to know", "bye", "goodbye", "see ya", "perfect",
    ];
    let words: Vec<&str> = norm.split_whitespace().collect();
    ACKS.contains(&norm) || (words.len() <= 4 && (norm.starts_with("thanks") || norm.starts_with("thank you")))
}

fn is_memory_recall_query(norm: &str) -> bool {
    let asks_about_prompts = contains_any(
        norm,
        &[
            "my first prompt", "my 1st prompt", "my second prompt", "my 2nd prompt",
            "my third prompt", "my 3rd prompt", "my fourth prompt", "my 4th prompt",
            "my fifth prompt", "my 5th prompt", "my last prompt", "my previous prompt",
            "my first question", "my 1st question", "my second question", "my 2nd question",
            "my third question", "my 3rd question", "my last question", "my previous question",
            "my first message", "my second message", "my third message", "my last message",
            "what did i ask", "what did i say", "what have i asked", "what i asked",
            "list my prompts", "list my questions", "show my prompts", "how many questions",
            "how many prompts", "how many messages", "remind me what i asked",
            "what was prompt", "what was my prompt", "what did we talk about",
            "what have we talked about", "recap our chat", "recap our conversation",
            "summarize our chat", "summarize our conversation", "chat history",
            "conversation history", "earlier you said", "what did you say earlier",
            "what did you say about", "what was your first answer", "what was your second answer",
            "what was your last answer", "your previous answer", "do you remember what i",
        ],
    );
    if asks_about_prompts {
        return true;
    }
    // Catch flexible phrasings like "what was the 2nd prompt I sent" or "my prompt #2"
    let has_chat_noun = contains_any(norm, &["prompt", "question", "message", "asked", "conversation"]);
    let has_memory_cue = contains_any(
        norm,
        &["what was", "remember", "earlier", "before this", "so far", "how many", "first", "second", "third", "1st", "2nd", "3rd", "previous", "last"],
    );
    has_chat_noun && has_memory_cue && contains_any(norm, &["i ", "my ", "we ", "our ", "me "])
}

fn is_concise_recap_query(norm: &str) -> bool {
    contains_any(
        norm,
        &[
            "tldr", "tl dr", "summarize that", "summary of that", "in one sentence",
            "in one line", "one line", "shorter", "keep it short", "keep it brief",
            "short version", "too long", "bottom line", "give me the gist", "say that simply",
            "in plain english", "simpler",
        ],
    )
}

fn is_constraint_pivot_query(norm: &str) -> bool {
    contains_any(
        norm,
        &[
            "too strict", "too hard", "won't work", "wont work", "doesn't work for me",
            "doesnt work for me", "i can't", "i cant", "i cannot", "i don't want to",
            "i dont want to", "i work at night", "i have to use", "i need to keep",
            "i need terminal", "i need brave", "not realistic", "something easier",
            "lighter option", "another option", "other option", "alternative",
            "what else", "instead of", "besides that", "apart from that", "other than",
            "don't like", "dont like", "skip #", "not #1", "not #2",
        ],
    )
}

fn is_resolution_request(norm: &str) -> bool {
    contains_any(
        norm,
        &[
            "resolve", "solve", "fix", "how to", "how do i", "how can i",
            "deal with", "handle", "tackle", "address", "reduce", "prevent",
            "stop", "avoid", "overcome", "cut down", "eliminate", "minimize",
            "what should i do", "steps to", "plan for",
        ],
    )
}

/// Finds the closest matching bullet/action from the previous assistant reply when
/// the user pastes, quotes, or paraphrases a specific part of what the Twin just said.
fn match_prior_snippet(question: &str, last_asst: &ChatTurn) -> Option<String> {
    let q_norm = normalize_utterance(question);
    let q_words: BTreeSet<&str> = q_norm
        .split_whitespace()
        .filter(|w| w.len() >= 4 && !is_stop_word(w))
        .collect();
    if q_words.is_empty() {
        return None;
    }

    let mut best: Option<(usize, String)> = None;
    for candidate in last_asst.evidence.iter().chain(last_asst.actions.iter()) {
        let c_norm = normalize_utterance(candidate);
        // Direct substring match (e.g. user copied a bullet or clause verbatim)
        if c_norm.len() >= 14 && q_norm.contains(&c_norm) {
            return Some(candidate.clone());
        }
        let c_words: BTreeSet<&str> = c_norm
            .split_whitespace()
            .filter(|w| w.len() >= 4 && !is_stop_word(w))
            .collect();
        if c_words.is_empty() {
            continue;
        }
        let overlap = q_words.intersection(&c_words).count();
        let min_needed = if c_words.len() <= 4 { 2 } else { 3 };
        if overlap >= min_needed && best.as_ref().is_none_or(|(b, _)| overlap > *b) {
            best = Some((overlap, candidate.clone()));
        }
    }
    best.map(|(_, s)| s)
}

fn is_stop_word(w: &str) -> bool {
    matches!(
        w,
        "this" | "that" | "with" | "from" | "your" | "about" | "have" | "what"
            | "when" | "where" | "which" | "issue" | "problem" | "help" | "resolve"
            | "solve" | "explain" | "tell" | "more" | "into" | "during" | "your's"
            | "there" | "their" | "they" | "them" | "would" | "could" | "should"
            | "really" | "does" | "doing" | "make" | "some" | "just"
    )
}

fn truncate_words(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars).collect();
    let clean = match prefix.rfind(' ') {
        Some(pos) if pos >= max_chars / 2 => prefix[..pos].trim_end_matches(|c: char| !c.is_alphanumeric()),
        _ => prefix.trim_end(),
    };
    format!("{clean}…")
}

fn is_targeted_followup_query(norm: &str, question: &str, history: &[ChatTurn]) -> bool {
    let Some(last_asst) = history.iter().rev().find(|t| t.role == "assistant") else {
        return false;
    };
    // 0. User pasted, quoted, or closely referenced a specific bullet/action from the last reply!
    if match_prior_snippet(question, last_asst).is_some() {
        return true;
    }
    // 1. Explicit ordinal reference to a specific part of the previous reply ("#1", "second one", "step 2", "point 1")
    if parse_ordinal(norm).is_some()
        && contains_any(
            norm,
            &[
                "#1", "#2", "#3", "#4", "first one", "second one", "third one",
                "point", "move", "step", "action", "recommendation", "suggestion",
                "tip", "bullet", "item", "part", "one", "that", "explain", "how",
                "resolve", "fix",
            ],
        )
    {
        return true;
    }
    // 2. Direct conceptual or resolution question pointing at something the assistant just said
    if contains_any(
        norm,
        &[
            "what do you mean", "what does that mean", "what is feedskimming",
            "what is feed skimming", "what are checks", "what are quick checks",
            "why did you say", "why did you mention", "why did you call me",
            "explain the", "explain my", "tell me more about the", "tell me more about my",
            "walk me through", "how do i start", "where do i start", "how do i do that",
            "how would i do that", "expand on that", "elaborate on",
            "resolve this", "fix this", "solve this", "handle this", "deal with this",
            "this issue", "this problem", "this vulnerability", "this reflex",
        ],
    ) {
        return true;
    }
    // 3. Follow-up referencing a specific metric/window/entity that appeared in the assistant's last reply
    let last_blob = format!(
        "{} {} {}",
        last_asst.content.to_ascii_lowercase(),
        last_asst.evidence.join(" ").to_ascii_lowercase(),
        last_asst.actions.join(" ").to_ascii_lowercase()
    );
    let follow_markers = [
        "why", "what about", "explain", "more on", "more about", "how about", "focus on",
        "how to", "how do i", "resolve", "solve", "fix", "reduce", "prevent", "stop", "deal with",
    ];
    if contains_any(norm, &follow_markers) {
        for anchor in [
            "check", "re-check", "recheck", "median", "longest", "peak", "late night",
            "morning", "afternoon", "evening", "reflex", "switch", "interrupt",
            "vulnerability", "feedskimming", "feed skimming", "writing", "debugging",
            "research", "x mirror", "skimmed", "on x",
        ] {
            if norm.contains(anchor) && last_blob.contains(anchor) {
                return true;
            }
        }
    }
    false
}

fn classify_dialogue_act(
    decider: &dyn DecisionModel,
    digest: &TwinDigest,
    question: &str,
    history: &[ChatTurn],
    prev_lens: Option<QueryLens>,
) -> DialogueAct {
    let norm = normalize_utterance(question);

    // 0. Conversation memory & meta-recall ("what was my second prompt?", "recap our chat")
    if is_memory_recall_query(&norm) {
        return DialogueAct::MemoryRecall;
    }

    // 1. Short / clear greetings ("hi", "hey", "hello there", "good morning", "how are you")
    if is_greeting_utterance(&norm) {
        return DialogueAct::Greeting;
    }

    // 2. Short acknowledgements / closings ("thanks", "ok", "got it", "cool", "makes sense")
    if is_ack_utterance(&norm) {
        return DialogueAct::Ack;
    }

    // 3. Help / capability questions
    if contains_any(
        &norm,
        &[
            "what can you do", "what can i ask", "how do you work", "who are you",
            "what are you", "help me use", "capabilities",
        ],
    ) || norm == "help"
    {
        return DialogueAct::Help;
    }

    // 4. Concise recap of the previous answer ("summarize that in one sentence", "tl;dr", "shorter")
    if !history.is_empty() && is_concise_recap_query(&norm) {
        return DialogueAct::ConciseRecap;
    }

    // 5. Challenge / skepticism / verification ("are you sure?", "really?", "prove it", "how do you know?")
    if contains_any(
        &norm,
        &[
            "are you sure", "you sure", "r u sure", "really", "for real", "prove it",
            "show proof", "how do you know", "why do you say", "is that accurate",
            "is that true", "is that right", "that right", "doubt", "no way",
            "seriously", "dont believe", "don't believe", "bullshit", "not true",
            "are u sure", "confident", "how sure", "wait what", "seems wrong",
            "doesn't seem right", "doesnt seem right", "accurate",
        ],
    ) {
        return DialogueAct::Challenge;
    }

    // 6. User constraint / pushback / alternative ("I work at night", "too strict", "I can't do #1", "what else?")
    if !history.is_empty() && is_constraint_pivot_query(&norm) {
        return DialogueAct::ConstraintPivot;
    }

    // 7. Targeted follow-up on a specific part/item/metric of the previous reply ("explain #2", "how to resolve: Late Night...")
    if !history.is_empty() && is_targeted_followup_query(&norm, question, history) {
        return DialogueAct::TargetedFollowUp;
    }

    // 8. Clear off-topic cues before generic words like "today"
    if contains_any(
        &norm,
        &[
            "weather", "forecast", "tell me a joke", "write a python", "write code",
            "capital of", "recipe for", "stock price", "bitcoin price", "translate",
            "who won", "president of",
        ],
    ) {
        return DialogueAct::OffTopic;
    }

    // 9. Explicit analytical report intent (always runs the deterministic structured report)
    if has_explicit_report_cue(&norm) {
        return DialogueAct::Report;
    }

    // 10. Direct entity question ("what about Antigravity?", "how much time on Terminal?", "tell me about x.com")
    if find_matching_entity_name(digest, question).is_some() {
        return DialogueAct::EntityLookup;
    }

    // 11. Conversational drill-down when following up on an earlier turn ("why?", "tell me more", "explain that")
    if prev_lens.is_some()
        && (matches!(norm.as_str(), "why" | "how" | "more" | "and" | "so" | "really" | "what else" | "go on")
            || contains_any(
                &norm,
                &[
                    "tell me more", "explain", "break that down", "break it down",
                    "dig deeper", "go deeper", "elaborate", "expand on", "why does that",
                    "why is that", "why though", "more detail", "more details", "show me more",
                ],
            ))
    {
        return DialogueAct::DrillDown;
    }

    // 12. Ambiguous utterance: ask the calibrated SemIf DecisionModel (Qwen3-0.6B)
    //     with rich conversation context so it classifies what the user really wants!
    let user_prompts: Vec<&str> = history
        .iter()
        .filter(|t| t.role == "user")
        .map(|t| t.content.as_str())
        .collect();
    let prior_summary = history
        .iter()
        .rev()
        .find(|t| t.role == "assistant")
        .map(|t| {
            let l = t.lens.as_deref().unwrap_or("Chat");
            let d = t.diagnosis.as_deref().unwrap_or("");
            format!(
                "prior_user_prompts={} prior_lens={l} prior_diag=\"{d}\" prior_reply=\"{}\"",
                user_prompts.len(),
                t.content.chars().take(120).collect::<String>()
            )
        })
        .unwrap_or_else(|| "prior_turn=none".into());
    let state = format!("user_message=\"{}\" {prior_summary}", question.chars().take(180).collect::<String>());
    let options = [
        "Greeting: casual hello, greeting, or small-talk opener",
        "Challenge: questioning accuracy, asking 'are you sure', or requesting proof for the previous claim",
        "TargetedFollowUp: asking about a specific part, point, metric, or action from the assistant's previous answer",
        "MemoryRecall: asking what the user previously asked, recalling an earlier prompt, or recapping the chat",
        "ConstraintPivot: pushing back on a recommendation, stating a personal constraint, or asking for an easier alternative",
        "Report: genuine new question about the user's tracked computer activity, time use, focus, habits, or persona",
        "Ack: short acknowledgement, thanks, agreement, or wrapping up",
        "OffTopic: unrelated general knowledge, weather, jokes, or coding request outside their tracked computer activity",
    ];
    let probs = decider.decide(
        &state,
        "Which conversational intent best matches what the user wants in this turn?",
        &options,
    );
    let best = probs
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(idx, &p)| (idx, p))
        .unwrap_or((5, 0.5));
    match best.0 {
        0 if best.1 >= 0.45 => DialogueAct::Greeting,
        1 if best.1 >= 0.45 => DialogueAct::Challenge,
        2 if best.1 >= 0.45 && !history.is_empty() => DialogueAct::TargetedFollowUp,
        3 if best.1 >= 0.45 => DialogueAct::MemoryRecall,
        4 if best.1 >= 0.45 && !history.is_empty() => DialogueAct::ConstraintPivot,
        6 if best.1 >= 0.45 => DialogueAct::Ack,
        7 if best.1 >= 0.55 => DialogueAct::OffTopic,
        _ => DialogueAct::Report,
    }
}

/// Parses 0-based ordinal index (`first` -> 0, `second` -> 1, `#3` -> 2, etc.).
fn parse_ordinal(norm: &str) -> Option<usize> {
    let checks: &[(&[&str], usize)] = &[
        (&["first", "1st", "#1", "number 1", "point 1", "step 1", "move 1", "prompt 1", "question 1", "option 1"], 0),
        (&["second", "2nd", "#2", "number 2", "point 2", "step 2", "move 2", "prompt 2", "question 2", "option 2"], 1),
        (&["third", "3rd", "#3", "number 3", "point 3", "step 3", "move 3", "prompt 3", "question 3", "option 3"], 2),
        (&["fourth", "4th", "#4", "number 4", "point 4", "step 4", "prompt 4", "question 4"], 3),
        (&["fifth", "5th", "#5", "number 5", "prompt 5", "question 5"], 4),
        (&["sixth", "6th", "#6", "prompt 6", "question 6"], 5),
        (&["seventh", "7th", "#7", "prompt 7", "question 7"], 6),
        (&["eighth", "8th", "#8", "prompt 8", "question 8"], 7),
        (&["ninth", "9th", "#9", "prompt 9", "question 9"], 8),
        (&["tenth", "10th", "#10", "prompt 10", "question 10"], 9),
    ];
    for (needles, idx) in checks {
        if contains_any(norm, needles) {
            return Some(*idx);
        }
    }
    None
}

fn ordinal_label(idx: usize) -> String {
    match idx + 1 {
        1 => "1st".into(),
        2 => "2nd".into(),
        3 => "3rd".into(),
        n => format!("{n}th"),
    }
}

/// Answers meta-memory questions about the conversation itself:
/// "what was my second prompt?", "what did I ask first?", "how many questions did I ask?",
/// "recap our chat", "what did you say about x.com?".
fn build_memory_recall_response(
    d: &TwinDigest,
    question: &str,
    history: &[ChatTurn],
) -> AnalysisResponse {
    let norm = normalize_utterance(question);
    let conf_pct = (d.confidence * 100.0).round() as u8;
    let user_turns: Vec<&ChatTurn> = history.iter().filter(|t| t.role == "user").collect();
    let asst_turns: Vec<&ChatTurn> = history.iter().filter(|t| t.role == "assistant").collect();

    if user_turns.is_empty() {
        return AnalysisResponse {
            lens: QueryLens::Overview,
            style: "chat",
            diagnosis: "Conversation Memory".into(),
            confidence_pct: conf_pct,
            headline: "This is actually your **1st prompt** in this chat — we haven't had any earlier messages yet! Ask me anything about your Twin and I'll keep track as we go.".into(),
            slm_note: None,
            evidence: Vec::new(),
            actions: Vec::new(),
            visuals: Vec::new(),
            follow_ups: vec![
                "Where do I usually waste my time on?".into(),
                "What type of a person am I?".into(),
            ],
        };
    }

    let asks_about_assistant = contains_any(
        &norm,
        &["your first", "your second", "your third", "your last", "your previous", "did you say", "you said"],
    );

    // Topic lookup inside conversation ("what did you say about x.com?" / "what did I ask about focus?")
    if let Some(topic_pos) = norm.find("about ") {
        let needle = norm[topic_pos + 6..].trim();
        if needle.len() >= 2 && !matches!(needle, "that" | "it" | "this" | "me") {
            let mut hits = Vec::new();
            for (idx, u) in user_turns.iter().enumerate() {
                let a = asst_turns.get(idx);
                let u_hit = u.content.to_ascii_lowercase().contains(needle);
                let a_hit = a.is_some_and(|t| {
                    t.content.to_ascii_lowercase().contains(needle)
                        || t.evidence.iter().any(|e| e.to_ascii_lowercase().contains(needle))
                        || t.actions.iter().any(|ac| ac.to_ascii_lowercase().contains(needle))
                });
                if u_hit || a_hit {
                    let reply_snip = a
                        .map(|t| t.content.chars().take(160).collect::<String>())
                        .unwrap_or_default();
                    hits.push(format!(
                        "Prompt #{} (“{}”): {}",
                        idx + 1,
                        u.content,
                        if reply_snip.is_empty() { "discussed in this turn".into() } else { reply_snip }
                    ));
                }
            }
            if !hits.is_empty() {
                return AnalysisResponse {
                    lens: QueryLens::Overview,
                    style: "chat",
                    diagnosis: "Conversation Memory".into(),
                    confidence_pct: conf_pct,
                    headline: format!(
                        "Here's what came up earlier about **“{needle}”** ({} matching turn{}):",
                        hits.len(),
                        if hits.len() == 1 { "" } else { "s" }
                    ),
                    slm_note: None,
                    evidence: hits,
                    actions: Vec::new(),
                    visuals: Vec::new(),
                    follow_ups: vec![
                        format!("Give me a fresh breakdown on {needle}"),
                        "What else did we talk about?".into(),
                    ],
                };
            }
        }
    }

    // Specific ordinal or "last/previous" prompt/answer recall
    let target_idx = if let Some(idx) = parse_ordinal(&norm) {
        Some(idx)
    } else if contains_any(&norm, &["last", "previous", "prior", "before this", "just asked", "latest"]) {
        Some(user_turns.len().saturating_sub(1))
    } else {
        None
    };

    if let Some(idx) = target_idx {
        if asks_about_assistant {
            if let Some(a) = asst_turns.get(idx) {
                let prompt_ref = user_turns
                    .get(idx)
                    .map(|u| format!(" (in response to your {} prompt “{}”)", ordinal_label(idx), u.content))
                    .unwrap_or_default();
                return AnalysisResponse {
                    lens: QueryLens::Overview,
                    style: "chat",
                    diagnosis: format!("Recall · {} Reply", ordinal_label(idx)),
                    confidence_pct: conf_pct,
                    headline: format!(
                        "My **{} reply**{prompt_ref} was: {}",
                        ordinal_label(idx),
                        a.content
                    ),
                    slm_note: a.actions.first().map(|act| format!("Top action suggested there: {act}")),
                    evidence: Vec::new(),
                    actions: Vec::new(),
                    visuals: Vec::new(),
                    follow_ups: vec![
                        "Explain #1 from that answer".into(),
                        "Recap everything we talked about".into(),
                    ],
                };
            }
        } else if let Some(u) = user_turns.get(idx) {
            let reply_note = asst_turns.get(idx).map(|a| {
                let diag = a.diagnosis.as_deref().or(a.lens.as_deref()).unwrap_or("Twin analysis");
                format!("I answered under {diag}: {}", truncate_words(&a.content, 180))
            });
            let mut evidence = Vec::new();
            if user_turns.len() > 1 {
                evidence.push(format!(
                    "So far before this message you've sent {} prompts ({}).",
                    user_turns.len(),
                    user_turns
                        .iter()
                        .enumerate()
                        .map(|(i, t)| format!("#{} “{}”", i + 1, truncate_words(&t.content, 56)))
                        .collect::<Vec<_>>()
                        .join(" · ")
                ));
            }
            return AnalysisResponse {
                lens: QueryLens::Overview,
                style: "chat",
                diagnosis: format!("Recall · {} Prompt", ordinal_label(idx)),
                confidence_pct: conf_pct,
                headline: format!(
                    "Your **{} prompt** was: **“{}”**",
                    ordinal_label(idx),
                    u.content
                ),
                slm_note: reply_note,
                evidence,
                actions: Vec::new(),
                visuals: Vec::new(),
                follow_ups: vec![
                    "Recap our whole chat so far".into(),
                    "Dig deeper into my last question".into(),
                ],
            };
        } else {
            let list: Vec<String> = user_turns
                .iter()
                .enumerate()
                .map(|(i, t)| format!("#{}: “{}”", i + 1, t.content))
                .collect();
            return AnalysisResponse {
                lens: QueryLens::Overview,
                style: "chat",
                diagnosis: "Conversation Memory".into(),
                confidence_pct: conf_pct,
                headline: format!(
                    "You've only sent **{} prompt{}** before this one, so there isn't a {} earlier prompt yet (this message is #{}).",
                    user_turns.len(),
                    if user_turns.len() == 1 { "" } else { "s" },
                    ordinal_label(idx),
                    user_turns.len() + 1
                ),
                slm_note: None,
                evidence: list,
                actions: Vec::new(),
                visuals: Vec::new(),
                follow_ups: vec!["Where do I usually waste my time on?".into()],
            };
        }
    }

    // Full conversation recap / count
    let items: Vec<String> = user_turns
        .iter()
        .enumerate()
        .map(|(i, u)| {
            let diag = asst_turns
                .get(i)
                .and_then(|a| a.diagnosis.as_deref().or(a.lens.as_deref()))
                .unwrap_or("Replied");
            format!("#{}: “{}” → {}", i + 1, u.content, diag)
        })
        .collect();
    AnalysisResponse {
        lens: QueryLens::Overview,
        style: "chat",
        diagnosis: format!("Chat Recap · {} Prior Prompts", user_turns.len()),
        confidence_pct: conf_pct,
        headline: format!(
            "Before this message, you've asked **{} question{}** in this chat. Here's the exact thread so far:",
            user_turns.len(),
            if user_turns.len() == 1 { "" } else { "s" }
        ),
        slm_note: None,
        evidence: items,
        actions: Vec::new(),
        visuals: Vec::new(),
        follow_ups: vec![
            "Dig deeper into my last topic".into(),
            "What is the #1 thing I should change?".into(),
        ],
    }
}

/// Condenses the previous assistant reply into a single crisp, data-backed sentence.
fn build_concise_recap_response(
    d: &TwinDigest,
    history: &[ChatTurn],
    prev_lens: Option<QueryLens>,
) -> AnalysisResponse {
    let conf_pct = (d.confidence * 100.0).round() as u8;
    let last_asst = history.iter().rev().find(|t| t.role == "assistant");
    let lens = prev_lens.unwrap_or(QueryLens::Overview);

    let one_liner = match lens {
        QueryLens::TimeWaste => {
            if let Some(sink) = d.top_waste_sources.first() {
                format!(
                    "**TL;DR:** Only **{}%** ({}) is passive drift — almost all on **{}** — while **{}** rapid `<30s` re-checks are your real focus tax.",
                    pct(d.waste_secs, d.total_attended_secs),
                    fmt_dur(d.waste_secs),
                    sink.name,
                    d.checks_count
                )
            } else {
                format!(
                    "**TL;DR:** Almost zero passive waste (**{}%**); your only friction is **{}** quick `<30s` app switches.",
                    pct(d.waste_secs, d.total_attended_secs),
                    d.checks_count
                )
            }
        }
        QueryLens::Persona => format!(
            "**TL;DR:** You spend **{}%** of your time in intentional deep work anchored in **{}**, moving in fast **{}** median bursts (peak **{}**).",
            pct(d.deep_secs, d.total_attended_secs),
            d.top_deep_sources.first().map(|s| s.name.as_str()).unwrap_or("your main tools"),
            fmt_dur(d.focus_median_secs),
            fmt_dur(d.focus_longest_secs)
        ),
        QueryLens::Optimization => format!(
            "**TL;DR:** Protect **{}** for **{}**, push your **{}** median run past 5m, and keep **{}** outside focus blocks.",
            d.peak_focus_window.unwrap_or("your prime window"),
            d.top_deep_sources.first().map(|s| s.name.as_str()).unwrap_or("deep work"),
            fmt_dur(d.focus_median_secs),
            d.top_waste_sources.first().map(|s| s.name.as_str()).unwrap_or("feeds")
        ),
        _ => last_asst
            .map(|a| format!("**TL;DR:** {}", a.content.split('.').next().unwrap_or(&a.content).trim()))
            .unwrap_or_else(|| {
                format!(
                    "**TL;DR:** **{}** tracked — **{}%** deep work, **{}%** drift.",
                    fmt_dur(d.total_attended_secs),
                    pct(d.deep_secs, d.total_attended_secs),
                    pct(d.waste_secs, d.total_attended_secs)
                )
            }),
    };

    AnalysisResponse {
        lens,
        style: "chat",
        diagnosis: "Short Version".into(),
        confidence_pct: conf_pct,
        headline: one_liner,
        slm_note: None,
        evidence: Vec::new(),
        actions: Vec::new(),
        visuals: Vec::new(),
        follow_ups: vec![
            "Give me one concrete thing to do right now".into(),
            "Explain the numbers behind that".into(),
        ],
    }
}

/// Responds directly when the user pushes back on a recommendation or shares a personal constraint
/// ("I work at night", "I don't want to block x.com", "I can't do #1", "too strict, give me something lighter").
fn build_constraint_pivot_response(
    d: &TwinDigest,
    question: &str,
    history: &[ChatTurn],
    prev_lens: Option<QueryLens>,
) -> AnalysisResponse {
    let norm = normalize_utterance(question);
    let conf_pct = (d.confidence * 100.0).round() as u8;
    let last_asst = history.iter().rev().find(|t| t.role == "assistant");
    let lens = prev_lens.unwrap_or(QueryLens::Optimization);
    let rejected_item = parse_ordinal(&norm)
        .and_then(|idx| last_asst.and_then(|a| a.actions.get(idx).or_else(|| a.evidence.get(idx))))
        .cloned();

    let anchor = d
        .top_deep_sources
        .first()
        .map(|s| s.name.as_str())
        .unwrap_or("your primary work app");
    let sink = d
        .top_waste_sources
        .first()
        .map(|s| s.name.as_str())
        .unwrap_or("social feeds");

    let acknowledgement = if let Some(item) = &rejected_item {
        format!("Fair — let's drop **“{}”** and adapt around what actually fits your routine.", item)
    } else if contains_any(&norm, &["night", "late"]) {
        "Fair — if **Late Night** is genuinely when you work best, don't fight your schedule; work with it.".into()
    } else if contains_any(&norm, &["block", "x.com", "social"]) {
        format!("Fair — you don't need a hard blocker on **{sink}** if that feels too rigid.")
    } else {
        "Got it — let's take your constraint seriously and switch to lighter, lower-friction moves that still fit your real numbers.".into()
    };

    let mut alternatives = Vec::new();
    alternatives.push(format!(
        "Use a soft 10-second friction rule instead of blocking: keep `{sink}` closed in a separate browser profile or pinned window, so opening it is a deliberate choice rather than an automatic tab flip."
    ));
    alternatives.push(format!(
        "Micro-sprint instead of marathon blocks: your median run is {} — just commit to ONE uninterrupted 10-minute timer inside `{anchor}` before allowing any quick switch (you've already proved {} is possible).",
        fmt_dur(d.focus_median_secs),
        fmt_dur(d.focus_longest_secs)
    ));
    if d.breaks_count < 3 {
        alternatives.push(
            "Take one real 3-minute eyes-off-screen Break after every 30–40m stretch — it cuts restless sub-30s checking without restricting which apps you're allowed to use.".into()
        );
    } else {
        alternatives.push(
            "If an app or category is off-the-clock or noisy, toggle it off in Settings → Tracking so your Twin stays focused on what you care about.".into()
        );
    }

    AnalysisResponse {
        lens,
        style: "chat",
        diagnosis: "Adapted to Your Constraint".into(),
        confidence_pct: conf_pct,
        headline: acknowledgement,
        slm_note: Some(format!(
            "Grounded in your {} median run, {} peak, and {} quick checks — zero strict blockers required.",
            fmt_dur(d.focus_median_secs),
            fmt_dur(d.focus_longest_secs),
            d.checks_count
        )),
        evidence: Vec::new(),
        actions: alternatives,
        visuals: Vec::new(),
        follow_ups: vec![
            "Walk me through #1".into(),
            "Summarize that in one sentence".into(),
        ],
    }
}

/// Handles a targeted follow-up zooming in on a specific action (`#1`/`#2`), evidence bullet,
/// metric (`checks`, `median`, `Late Night`, `FeedSkimming`, `reflex`), or diagnosis from the last reply.
fn build_targeted_followup_response(
    d: &TwinDigest,
    question: &str,
    history: &[ChatTurn],
    prev_lens: Option<QueryLens>,
) -> Option<AnalysisResponse> {
    let last_asst = history.iter().rev().find(|t| t.role == "assistant")?;
    let norm = normalize_utterance(question);
    let conf_pct = (d.confidence * 100.0).round() as u8;
    let lens = prev_lens.unwrap_or(QueryLens::Overview);
    let wants_resolution = is_resolution_request(&norm);
    let matched_snippet = match_prior_snippet(question, last_asst);

    // 1. Specific time-of-day window or vulnerability ("how to resolve: Time-of-day vulnerability: Late Night (00–06)")
    let explicit_window = [(0usize, "morning"), (1, "afternoon"), (2, "evening"), (3, "late night")]
        .into_iter()
        .find(|(idx, key)| norm.contains(key) || (*idx == 3 && norm.contains("night")))
        .map(|(idx, _)| idx)
        .or_else(|| {
            if contains_any(&norm, &["time of day", "vulnerability", "distraction share"]) {
                d.peak_waste_window.and_then(|lbl| d.windows.iter().position(|w| w.label == lbl))
            } else {
                None
            }
        });

    if let Some(w_idx) = explicit_window {
        let w = &d.windows[w_idx];
        let sink = d.top_waste_sources.first().map(|s| s.name.as_str()).unwrap_or("social feeds");
        let anchor = d.top_deep_sources.first().map(|s| s.name.as_str()).unwrap_or("your main work app");
        let other_windows: Vec<String> = d
            .windows
            .iter()
            .enumerate()
            .filter(|(i, win)| *i != w_idx && win.attended_secs >= 15.0)
            .map(|(_, win)| {
                format!(
                    "{}: {} ({}% deep · {}% drift)",
                    win.label,
                    fmt_dur(win.attended_secs),
                    pct(win.deep_secs, win.attended_secs),
                    pct(win.waste_secs, win.attended_secs)
                )
            })
            .collect();

        let mut evidence = vec![format!(
            "{}: {} attended — {}% deep intentional work ({}) vs. {}% passive drift ({}).",
            w.label,
            fmt_dur(w.attended_secs),
            pct(w.deep_secs, w.attended_secs),
            fmt_dur(w.deep_secs),
            pct(w.waste_secs, w.attended_secs),
            fmt_dur(w.waste_secs)
        )];
        if !other_windows.is_empty() {
            evidence.push(format!("Compared to your other active windows: {}.", other_windows.join(" · ")));
        }
        if let Some(sw) = d.switch_triggers.first() {
            evidence.push(format!(
                "Observed leak reflex: {} → {} within 60s ({}×).",
                sw.from, sw.to, sw.count
            ));
        }

        let (diagnosis, headline, actions) = if wants_resolution {
            let late_tip = if w_idx == 3 {
                format!(
                    "Set a hard browser boundary after 00:00: keep `{sink}` signed out or in a separate Brave profile so tired late-night clicks can't auto-open feeds."
                )
            } else {
                format!(
                    "Keep `{sink}` closed during {} and move any feed browsing to a separate browser profile or deliberate break window.",
                    w.label
                )
            };
            let fatigue_tip = if w_idx == 3 {
                format!(
                    "Use a fatigue cutoff during {}: when you catch two `<30s` re-checks in a row (you have {} total), stop and take a real 3-minute eyes-off-screen Break or wrap up instead of drifting.",
                    w.label, d.checks_count
                )
            } else {
                format!(
                    "Run a single 15-minute focus sprint in `{anchor}` at the start of {} before touching any browser feed tab.",
                    w.label
                )
            };
            let switch_tip = if let Some(sw) = d.switch_triggers.first() {
                format!(
                    "Break the `{}` → `{}` reflex ({}×) by parking `{}` in a separate macOS Space during {}.",
                    sw.from, sw.to, sw.count, sw.to, w.label
                )
            } else {
                format!(
                    "If you deliberately unwind with `{sink}` during {}, set a visible 5-minute timer so an unwind doesn't bleed back into work.",
                    w.label
                )
            };
            (
                format!("Resolving · {} Drift", w.label),
                format!(
                    "To resolve your **{}** distraction vulnerability: during that window you logged **{}** (**{}%** deep vs. **{}%** drift, led by **{}**) — the leak isn't huge raw time, it's fatigue turning brief pauses into quick feed flips.",
                    w.label,
                    fmt_dur(w.attended_secs),
                    pct(w.deep_secs, w.attended_secs),
                    pct(w.waste_secs, w.attended_secs),
                    sink
                ),
                vec![late_tip, fatigue_tip, switch_tip],
            )
        } else {
            (
                format!("Zooming In · {}", w.label),
                if w.attended_secs >= 15.0 {
                    format!(
                        "During **{}**, you logged **{}** of attended time: **{}%** deep intentional work ({}) vs. **{}%** passive drift ({}).",
                        w.label,
                        fmt_dur(w.attended_secs),
                        pct(w.deep_secs, w.attended_secs),
                        fmt_dur(w.deep_secs),
                        pct(w.waste_secs, w.attended_secs),
                        fmt_dur(w.waste_secs)
                    )
                } else {
                    format!("You have almost no tracked activity in **{}** ({}) in this window.", w.label, fmt_dur(w.attended_secs))
                },
                Vec::new(),
            )
        };

        return Some(AnalysisResponse {
            lens: QueryLens::FocusRhythm,
            style: if actions.is_empty() { "chat" } else { "report" },
            diagnosis,
            confidence_pct: conf_pct,
            headline,
            slm_note: None,
            evidence,
            actions,
            visuals: d.build_visuals(QueryLens::FocusRhythm).into_iter().take(1).collect(),
            follow_ups: vec![
                "That's too strict — give me a lighter option".into(),
                "Walk me through #1".into(),
            ],
        });
    }

    // 2. Focus interrupt / switch reflex ("how to resolve: jumping straight from Terminal -> x.com")
    if contains_any(&norm, &["interrupt", "reflex", "jumping straight", "switch trigger"])
        && let Some(sw) = d.switch_triggers.first()
    {
        return Some(AnalysisResponse {
            lens: QueryLens::TimeWaste,
            style: "chat",
            diagnosis: format!("Resolving · {} → {} Reflex", sw.from, sw.to),
            confidence_pct: conf_pct,
            headline: format!(
                "You jumped directly from **{}** straight to **{}** within 60 seconds **{} time{}** — that usually happens right when a build, command, or hard bug creates a 5-second waiting gap.",
                sw.from,
                sw.to,
                sw.count,
                if sw.count == 1 { "" } else { "s" }
            ),
            slm_note: Some(format!("Replacing the waiting-gap reflex matters more than willpower once `{}` is already open.", sw.to)),
            evidence: vec![
                format!("Observed direct deep-to-drift jump: {} → {} ({}× within 60s).", sw.from, sw.to, sw.count),
                format!("Total passive drift on {}: {}.", sw.to, fmt_dur(d.top_waste_sources.iter().find(|s| s.name == sw.to).map(|s| s.secs).unwrap_or(d.waste_secs))),
            ],
            actions: vec![
                format!("Keep `{}` closed in your active coding browser window so Cmd+Tabbing out of `{}` doesn't land straight on a feed.", sw.to, sw.from),
                format!("When waiting on `{}` (builds/tests), switch to your notes or take a 15-second physical stretch instead of opening `{}`.", sw.from, sw.to),
            ],
            visuals: Vec::new(),
            follow_ups: vec![
                "Summarize that in one sentence".into(),
                "What about my quick re-checks?".into(),
            ],
        });
    }

    // 3. X Mirror / On X bullet ("how to resolve: On X: 29 posts held your view, 6% skimmed")
    if contains_any(&norm, &["on x", "x mirror", "skimmed past", "posts held"]) && d.x_viewable_posts > 0 {
        let engaged = ((1.0 - d.x_skim_share) * 100.0).round().clamp(0.0, 100.0) as u64;
        return Some(AnalysisResponse {
            lens: QueryLens::TopicsAndTaste,
            style: "chat",
            diagnosis: "Zooming In · X Mirror".into(),
            confidence_pct: conf_pct,
            headline: format!(
                "On X, **{} posts** actually held your view (**{}%** engaged) while **{:.0}%** were skimmed past in `<1s` — so most of your X time is deliberate reading rather than mindless scrolling.",
                d.x_viewable_posts,
                engaged,
                d.x_skim_share * 100.0
            ),
            slm_note: if d.x_top_topics.is_empty() {
                None
            } else {
                Some(format!("Top X topics pulling your attention: {}.", d.x_top_topics.join(", ")))
            },
            evidence: Vec::new(),
            actions: if wants_resolution {
                vec![
                    "Use a curated X List (or direct bookmarks) instead of the algorithmic For You timeline so you keep the high-signal reading without the reflex checks.".into(),
                    "Batch X into two 5–10m windows outside deep work rather than opening it between tasks.".into(),
                ]
            } else {
                Vec::new()
            },
            visuals: d
                .build_visuals(QueryLens::TopicsAndTaste)
                .into_iter()
                .filter(|v| v.get("type").and_then(Value::as_str) == Some("donut"))
                .collect(),
            follow_ups: vec![
                "What topics hold my attention most?".into(),
                "How do I cut down my x.com drift concretely?".into(),
            ],
        });
    }

    // 4. User pointed at a numbered action or evidence item ("how do I do #1?", "explain the second one", "walk me through step 2")
    if let Some(idx) = parse_ordinal(&norm) {
        let wants_evidence = contains_any(&norm, &["bullet", "evidence", "fact", "stat"]);
        let picked = if wants_evidence {
            last_asst.evidence.get(idx).or_else(|| last_asst.actions.get(idx))
        } else {
            last_asst.actions.get(idx).or_else(|| last_asst.evidence.get(idx))
        };
        if let Some(item_text) = picked {
            let item_lower = item_text.to_ascii_lowercase();
            let mut steps = Vec::new();
            let mut evidence = vec![format!("From the previous turn ({}): {}", ordinal_label(idx), item_text)];
            let mut visuals = Vec::new();

            if item_lower.contains("check") || item_lower.contains("switch") || item_lower.contains("fragment") {
                let top_chk: Vec<String> = d.top_checked_sites.iter().map(|(s, c)| format!("{s} ({c}×)")).collect();
                if !top_chk.is_empty() {
                    evidence.push(format!("Exact `<30s` check hotspots right now: {}.", top_chk.join(", ")));
                }
                steps.push(format!(
                    "Start small: pick your #1 craft anchor (`{}`) and keep it full-screen for one 10-minute timer without Cmd+Tabbing.",
                    d.top_deep_sources.first().map(|s| s.name.as_str()).unwrap_or("your editor")
                ));
                steps.push("Park background apps (browser/chat) on a separate macOS Space so switching takes deliberate friction instead of a 1-second reflex.".into());
                visuals.push(build_checks_visual(d));
            } else if let Some(sink) = d.top_waste_sources.first()
                && item_lower.contains(&sink.name.to_ascii_lowercase())
            {
                evidence.push(format!(
                    "Current baseline on `{}`: {} across {} episodes ({} quick checks).",
                    sink.name,
                    fmt_dur(sink.secs),
                    sink.episodes,
                    sink.checks
                ));
                steps.push(format!(
                    "Close `{}` tabs before starting your {} block — keep a single bookmark for intentional 10-minute breaks.",
                    sink.name,
                    d.peak_focus_window.unwrap_or("deep work")
                ));
                steps.push(format!(
                    "After 25 minutes of uninterrupted work, take a deliberate break; cutting two-thirds of `{}` drift reclaims ~{}.",
                    sink.name,
                    fmt_dur((sink.secs * 0.65).max(60.0))
                ));
            } else {
                evidence.push(format!(
                    "Your current baseline: {} median focus run, {} proven peak, {}% deep focus across {}.",
                    fmt_dur(d.focus_median_secs),
                    fmt_dur(d.focus_longest_secs),
                    pct(d.deep_secs, d.total_attended_secs),
                    fmt_dur(d.total_attended_secs)
                ));
                steps.push(format!(
                    "Run this as a single low-stakes experiment in your next {} session and check Ask Twin afterward to see if your median run climbs past {}.",
                    d.peak_focus_window.unwrap_or("active"),
                    fmt_dur((d.focus_median_secs + 180.0).min(d.focus_longest_secs.max(300.0)))
                ));
                steps.push("If it feels too rigid, tell me what doesn't fit and I'll swap in a lighter alternative.".into());
            }

            return Some(AnalysisResponse {
                lens,
                style: "chat",
                diagnosis: format!("Zooming In · {} Point", ordinal_label(idx)),
                confidence_pct: conf_pct,
                headline: format!("Here's how to put **#{}** into practice: **“{}”**", idx + 1, item_text),
                slm_note: None,
                evidence,
                actions: steps,
                visuals,
                follow_ups: vec![
                    "That feels too strict — give me a lighter option".into(),
                    "Summarize that in one sentence".into(),
                ],
            });
        }
    }

    // 5. User zoomed into quick re-checks ("what do you mean by quick checks?" / "how to resolve compulsive <30s re-checks")
    if contains_any(&norm, &["check", "recheck", "re check", "quick check"]) {
        let top_chk: Vec<String> = d.top_checked_sites.iter().map(|(s, c)| format!("{s} ({c}×)")).collect();
        let actions = if wants_resolution {
            vec![
                format!(
                    "Keep `{}` full-screen or side-by-side in Split View with your secondary tool so you don't Cmd+Tab back and forth every 20 seconds.",
                    d.top_checked_sites.first().map(|(s, _)| s.as_str()).unwrap_or("your main app")
                ),
                "Batch quick lookups: jot down small questions for 10 minutes, then check browser/docs in one single pass.".into(),
            ]
        } else {
            Vec::new()
        };
        return Some(AnalysisResponse {
            lens: QueryLens::FocusRhythm,
            style: "chat",
            diagnosis: if wants_resolution {
                "Resolving · Quick Re-Checks".into()
            } else {
                "Zooming In · Quick Re-Checks".into()
            },
            confidence_pct: conf_pct,
            headline: format!(
                "A **quick check** is when you return to the same app or site for **under 30 seconds** within 10 minutes of leaving it. You logged **{}** of them — led by **{}**.",
                d.checks_count,
                if top_chk.is_empty() { "short context flips".into() } else { top_chk.join(", ") }
            ),
            slm_note: Some("Frequent <30s hops between dev tools (IDE ↔ Terminal ↔ Browser) aren't doomscrolling, but they still cut your median uninterrupted run down.".into()),
            evidence: vec![
                format!("Median uninterrupted focus run: {} (vs. proven peak {}).", fmt_dur(d.focus_median_secs), fmt_dur(d.focus_longest_secs)),
                format!("Average single-place episode length: {}.", fmt_dur(d.avg_live_episode_secs)),
            ],
            actions,
            visuals: vec![build_checks_visual(d)],
            follow_ups: vec![
                "How do I stretch my median focus run?".into(),
                "Are you sure about that?".into(),
            ],
        });
    }

    if contains_any(&norm, &["median", "longest", "peak run", "stamina", "focus run"]) {
        return Some(AnalysisResponse {
            lens: QueryLens::FocusRhythm,
            style: "chat",
            diagnosis: "Zooming In · Focus Stamina".into(),
            confidence_pct: conf_pct,
            headline: format!(
                "Your **median focus run** is **{}** (half of your same-category stretches end before that), while your **longest run** proves you can hold **{}** uninterrupted.",
                fmt_dur(d.focus_median_secs),
                fmt_dur(d.focus_longest_secs)
            ),
            slm_note: Some("A big gap between median and longest means focus capacity isn't the bottleneck — early tab/window switches are.".into()),
            evidence: vec![
                format!("Breaks recorded (3m+ idle): {} · Quick <30s re-checks: {}.", d.breaks_count, d.checks_count),
                format!("Typing velocity while active: {:.0} keys/min.", d.keys_per_active_min),
            ],
            actions: Vec::new(),
            visuals: d.build_visuals(QueryLens::FocusRhythm).into_iter().skip(1).collect(),
            follow_ups: vec![
                "What triggers my focus breaks?".into(),
                "Give me a realistic plan to raise my median".into(),
            ],
        });
    }

    if contains_any(&norm, &["feedskimming", "feed skimming"]) {
        let skim = d.intents.iter().find(|(i, _, _)| *i == Intent::FeedSkimming);
        return Some(AnalysisResponse {
            lens: QueryLens::TimeWaste,
            style: "chat",
            diagnosis: "Zooming In · FeedSkimming".into(),
            confidence_pct: conf_pct,
            headline: match skim {
                Some((_, secs, sh)) => format!(
                    "**FeedSkimming** is Atoshi's Task Intent for passive scrolling with low typing and rapid item turnover — it makes up **{} ({:.0}%)** of your classified intent time.",
                    fmt_dur(*secs),
                    sh * 100.0
                ),
                None => "**FeedSkimming** is Atoshi's Task Intent for passive timeline scrolling — right now you have **0s** of it in view.".into(),
            },
            slm_note: d.top_waste_sources.first().map(|s| format!("Main source: {} ({} across {} episodes).", s.name, fmt_dur(s.secs), s.episodes)),
            evidence: Vec::new(),
            actions: Vec::new(),
            visuals: Vec::new(),
            follow_ups: vec![
                "Which hours does that happen most?".into(),
                "How do I reduce it without hard blocking?".into(),
            ],
        });
    }

    // "What do you mean by <previous diagnosis>?"
    if contains_any(&norm, &["what do you mean", "what does that mean", "why did you call me", "why did you say"]) {
        let diag = last_asst.diagnosis.as_deref().unwrap_or("that summary");
        return Some(AnalysisResponse {
            lens,
            style: "chat",
            diagnosis: format!("Explaining · {diag}"),
            confidence_pct: conf_pct,
            headline: format!(
                "By **{diag}**, I mean what your exact numbers show: **{}%** intentional deep work ({}) vs. **{}%** drift ({}), moving at **{:.0} keys/min** with a **{}** median focus block (best **{}**).",
                pct(d.deep_secs, d.total_attended_secs),
                fmt_dur(d.deep_secs),
                pct(d.waste_secs, d.total_attended_secs),
                fmt_dur(d.waste_secs),
                d.keys_per_active_min,
                fmt_dur(d.focus_median_secs),
                fmt_dur(d.focus_longest_secs)
            ),
            slm_note: Some(format!("Directly following up on: “{}”", truncate_words(&last_asst.content, 160))),
            evidence: Vec::new(),
            actions: Vec::new(),
            visuals: Vec::new(),
            follow_ups: vec![
                "Are you sure about that?".into(),
                "Give me one concrete action from that".into(),
            ],
        });
    }

    // Fallback: user pasted/referenced another specific bullet from the previous answer
    if let Some(snippet) = matched_snippet {
        let anchor = d.top_deep_sources.first().map(|s| s.name.as_str()).unwrap_or("your primary work app");
        let sink = d.top_waste_sources.first().map(|s| s.name.as_str()).unwrap_or("social feeds");
        let headline = if wants_resolution {
            format!(
                "To address **“{}”** based on your {} tracked history ({}% deep focus, {}% drift):",
                truncate_words(&snippet, 120),
                fmt_dur(d.total_attended_secs),
                pct(d.deep_secs, d.total_attended_secs),
                pct(d.waste_secs, d.total_attended_secs)
            )
        } else {
            format!(
                "Zooming in on **“{}”**: across {} tracked history, you're at **{}%** deep focus with a **{}** median run (peak **{}**) and **{}** quick checks.",
                truncate_words(&snippet, 120),
                fmt_dur(d.total_attended_secs),
                pct(d.deep_secs, d.total_attended_secs),
                fmt_dur(d.focus_median_secs),
                fmt_dur(d.focus_longest_secs),
                d.checks_count
            )
        };
        return Some(AnalysisResponse {
            lens,
            style: "chat",
            diagnosis: if wants_resolution { "Targeted Fix".into() } else { "Zooming In".into() },
            confidence_pct: conf_pct,
            headline,
            slm_note: None,
            evidence: Vec::new(),
            actions: if wants_resolution {
                vec![
                    format!("Protect your {} window for `{anchor}` and keep `{sink}` out of your active browser window.", d.peak_focus_window.unwrap_or("peak focus")),
                    format!("Aim for one 15-minute uninterrupted run before allowing any app switch (lifting your {} median toward your {} peak).", fmt_dur(d.focus_median_secs), fmt_dur(d.focus_longest_secs)),
                ]
            } else {
                Vec::new()
            },
            visuals: Vec::new(),
            follow_ups: vec![
                "Give me a lighter alternative".into(),
                "Summarize that in one sentence".into(),
            ],
        });
    }

    None
}

fn build_checks_visual(d: &TwinDigest) -> Value {
    let max_c = d.top_checked_sites.iter().map(|(_, c)| *c as f64).fold(1.0_f64, f64::max);
    json!({
        "type": "bars",
        "title": "Top Quick Re-Check Places (<30s)",
        "items": d.top_checked_sites.iter().take(4).map(|(name, c)| json!({
            "label": name,
            "pct": ((*c as f64 / max_c) * 100.0).round().clamp(8.0, 100.0) as u64,
            "value_label": format!("{c}×"),
            "meta": "quick return",
            "tone": "cool",
        })).collect::<Vec<_>>()
    })
}

fn has_explicit_report_cue(q: &str) -> bool {
    contains_any(
        q,
        &[
            "waste", "wasting", "distract", "doomscroll", "procrastinat", "time sink",
            "lose time", "losing time", "leak", "bad habit", "scrolling", "cut down",
            "invest", "efficient", "improve", "optimize", "better use", "more productive",
            "what can i do", "what should i do", "advice", "fix my", "fix it", "fix that",
            "reclaim", "save time", "schedule", "blind spot", "how do i",
            "focus", "attention", "stamina", "when am i", "best hour", "peak hour",
            "time of day", "rhythm", "break", "context switch", "at night", "morning",
            "afternoon", "evening", "trigger", "recheck", "re check", "checks",
            "type of person", "type of a person", "kind of person", "who am i", "what am i",
            "describe me", "personality", "archetype", "my profile", "about me",
            "topic", "taste", "interest", "curious", "subject", "study",
            "reading about", "x mirror", "twitter", "on x",
            "summary", "overview", "my day", "today", "how much time", "my stats", "my data",
        ],
    )
}

fn find_matching_entity_name(d: &TwinDigest, question: &str) -> Option<String> {
    let q = question.to_ascii_lowercase();
    for src in &d.all_sources {
        let key = src.name.to_ascii_lowercase();
        if key.len() >= 3 && q.contains(&key) {
            return Some(src.name.clone());
        }
    }
    for (cat, _, _) in &d.categories {
        let key = cat.name().to_ascii_lowercase();
        if key.len() >= 4 && q.contains(&key) {
            return Some(cat.name().to_string());
        }
    }
    None
}

fn build_greeting_response(d: &TwinDigest, history: &[ChatTurn]) -> AnalysisResponse {
    let deep_pct = pct(d.deep_secs, d.total_attended_secs);
    let waste_pct = pct(d.waste_secs, d.total_attended_secs);
    let headline = if d.total_attended_secs < 5.0 {
        "Hey! I'm your local Atoshi Twin. I don't have tracked episodes in view yet — use your Mac normally for a few minutes (or backfill browser history in the Brave extension) and ask me anything about your focus or habits.".into()
    } else if !history.is_empty() {
        format!(
            "Hey again! Still here with your live Twin (**{}** tracked · **{}%** deep focus, **{}%** drift). What do you want to explore next?",
            fmt_dur(d.total_attended_secs),
            deep_pct,
            waste_pct
        )
    } else {
        format!(
            "Hey! I'm your local Atoshi Twin — watching **{}** of tracked activity right now (**{}%** deep focus, **{}%** passive drift). What do you want to dig into?",
            fmt_dur(d.total_attended_secs),
            deep_pct,
            waste_pct
        )
    };
    AnalysisResponse {
        lens: QueryLens::Overview,
        style: "chat",
        diagnosis: "Local Twin Chat".into(),
        confidence_pct: (d.confidence * 100.0).round() as u8,
        headline,
        slm_note: None,
        evidence: Vec::new(),
        actions: Vec::new(),
        visuals: Vec::new(),
        follow_ups: vec![
            "Where do I usually waste my time on?".into(),
            "What type of a person am I?".into(),
            "When am I most focused vs most distracted?".into(),
        ],
    }
}

fn build_ack_response(d: &TwinDigest, prev_lens: Option<QueryLens>) -> AnalysisResponse {
    let next_hint = match prev_lens {
        Some(QueryLens::TimeWaste) => "Want to turn that into a concrete daily focus schedule, or inspect your peak hours next?",
        Some(QueryLens::Persona) => "Want to look at your biggest blind spot, or check where time leaks right now?",
        Some(QueryLens::Optimization) => "Your Twin updates live as you work — come back after a focus block to see if your median run moves up.",
        _ => "Ask anytime — you can check any specific app, audit distractions, or test a follow-up question.",
    };
    AnalysisResponse {
        lens: prev_lens.unwrap_or(QueryLens::Overview),
        style: "chat",
        diagnosis: "Continuing Chat".into(),
        confidence_pct: (d.confidence * 100.0).round() as u8,
        headline: format!("Got it! {next_hint}"),
        slm_note: None,
        evidence: Vec::new(),
        actions: Vec::new(),
        visuals: Vec::new(),
        follow_ups: d.suggest_follow_ups(prev_lens.unwrap_or(QueryLens::Overview)),
    }
}

fn build_help_response(d: &TwinDigest) -> AnalysisResponse {
    AnalysisResponse {
        lens: QueryLens::Overview,
        style: "chat",
        diagnosis: "How Ask Twin Works".into(),
        confidence_pct: (d.confidence * 100.0).round() as u8,
        headline: "I read your sealed on-device Episodes and answer questions directly from your real numbers — no generic productivity filler. Ask about **time sinks**, **what type of person you are**, **focus stamina & peak hours**, **specific apps/sites**, or push back with **\"are you sure?\"** / **\"why?\"** to inspect the raw proof.".into(),
        slm_note: Some("Running 100% offline on Atoshi's Local SLM. If you want open-ended general chat + Twin analysis together, you can optionally connect Gemini, Claude, or ChatGPT in Settings.".into()),
        evidence: Vec::new(),
        actions: Vec::new(),
        visuals: Vec::new(),
        follow_ups: vec![
            "Where do I usually waste my time on?".into(),
            "What type of a person am I?".into(),
            "What can I do to invest my time more efficiently?".into(),
        ],
    }
}

fn build_offtopic_response(d: &TwinDigest) -> AnalysisResponse {
    AnalysisResponse {
        lens: QueryLens::Overview,
        style: "chat",
        diagnosis: "Scoped to Your Twin".into(),
        confidence_pct: (d.confidence * 100.0).round() as u8,
        headline: "I'm Atoshi's local **0.6B Twin analyst** — I'm built strictly to inspect your on-device activity, focus runs, apps, and habits rather than general web trivia or code generation.".into(),
        slm_note: Some("Ask me about your tracked time, distractions, rhythm, or any app you've used — or connect Gemini, Claude, or ChatGPT in Settings if you want a general-purpose cloud model.".into()),
        evidence: Vec::new(),
        actions: Vec::new(),
        visuals: Vec::new(),
        follow_ups: vec![
            "Where do I usually waste my time on?".into(),
            "How much time did I spend focused today?".into(),
        ],
    }
}

/// Directly answers skeptical pushback ("are you sure?", "really?", "prove it", "how do you know?")
/// by citing exact episode counts, sample confidence, receipts for the previous claim, and honest blind spots.
fn build_challenge_response(d: &TwinDigest, prev_lens: Option<QueryLens>) -> AnalysisResponse {
    let conf_pct = (d.confidence * 100.0).round() as u8;
    let total_eps = d.live_episodes + d.backfill_episodes;
    let lens = prev_lens.unwrap_or(QueryLens::Overview);

    let receipt = match lens {
        QueryLens::TimeWaste => {
            if let Some(top) = d.top_waste_sources.first() {
                format!(
                    "Specifically, I logged **{} episodes** on **{}** totaling **{}** (`{}`), plus **{}** total `<30s` rapid re-checks across apps.",
                    top.episodes,
                    top.name,
                    fmt_dur(top.secs),
                    top.primary_intent.map(|i| i.name()).unwrap_or("passive"),
                    d.checks_count
                )
            } else {
                format!(
                    "Specifically, passive feed drift is only **{}** ({}% of {}), while rapid `<30s` app re-checks happened **{} times**.",
                    fmt_dur(d.waste_secs),
                    pct(d.waste_secs, d.total_attended_secs),
                    fmt_dur(d.total_attended_secs),
                    d.checks_count
                )
            }
        }
        QueryLens::Persona => {
            let anchors: Vec<String> = d
                .top_deep_sources
                .iter()
                .take(3)
                .map(|s| format!("{} ({})", s.name, fmt_dur(s.secs)))
                .collect();
            format!(
                "That archetype comes directly from **{}%** deep/intentional time ({}) anchored in **{}**, a **{}** median focus run (peak **{}**), and **{:.0} keys/min** active output.",
                pct(d.deep_secs, d.total_attended_secs),
                fmt_dur(d.deep_secs),
                if anchors.is_empty() { "your active tools".into() } else { anchors.join(", ") },
                fmt_dur(d.focus_median_secs),
                fmt_dur(d.focus_longest_secs),
                d.keys_per_active_min
            )
        }
        QueryLens::FocusRhythm | QueryLens::Optimization => format!(
            "That comes directly from your **{}** median run vs. **{}** longest run, **{}** recorded breaks, **{}** `<30s` checks, and peak output during **{}**.",
            fmt_dur(d.focus_median_secs),
            fmt_dur(d.focus_longest_secs),
            d.breaks_count,
            d.checks_count,
            d.peak_focus_window.unwrap_or("your active sessions")
        ),
        _ => format!(
            "Every number comes straight from **{}** live episodes{} across **{}** tracked time ({}% deep vs. {}% passive drift).",
            d.live_episodes,
            if d.backfill_episodes > 0 { format!(" + {} backfilled", d.backfill_episodes) } else { String::new() },
            fmt_dur(d.total_attended_secs),
            pct(d.deep_secs, d.total_attended_secs),
            pct(d.waste_secs, d.total_attended_secs),
        ),
    };

    let caveat = if d.active_days <= 2 || d.total_attended_secs < 7200.0 {
        format!(
            "Honest caveat: your sample is still compact ({} across {} day{}), so longer-term patterns will sharpen as you log more days. Also, phone usage, off-Mac breaks, and any classes muted in Settings aren't counted.",
            fmt_dur(d.total_attended_secs),
            d.active_days.max(1),
            if d.active_days <= 1 { "" } else { "s" }
        )
    } else {
        "Honest caveat: Atoshi only sees attended time on this Mac in enabled Settings classes — phone distractions, offline meetings, or muted categories aren't included.".into()
    };

    let mut evidence = vec![
        format!(
            "Data sample: {} live episodes{} across {} day{} ({} attended · {}% sample confidence).",
            d.live_episodes,
            if d.backfill_episodes > 0 { format!(" + {} backfill", d.backfill_episodes) } else { String::new() },
            d.active_days.max(1),
            if d.active_days <= 1 { "" } else { "s" },
            fmt_dur(d.total_attended_secs),
            conf_pct
        ),
        caveat,
    ];
    if let Some(sw) = d.switch_triggers.first() {
        evidence.push(format!(
            "Direct transition observed: {} → {} within 60s ({}×).",
            sw.from, sw.to, sw.count
        ));
    }

    let gauge = json!({
        "type": "gauge",
        "title": "Evidence Confidence & Sample Depth",
        "left_label": "Episodes Logged",
        "left_value": format!("{total_eps}"),
        "right_label": "Confidence",
        "right_value": format!("{conf_pct}%"),
        "fill_pct": conf_pct.clamp(8, 100),
        "note": format!("{} attended across {} day{} · live + browser sensors", fmt_dur(d.total_attended_secs), d.active_days.max(1), if d.active_days <= 1 { "" } else { "s" }),
    });

    AnalysisResponse {
        lens,
        style: "chat",
        diagnosis: format!("Confidence Check · {conf_pct}% on {total_eps} Episodes"),
        confidence_pct: conf_pct,
        headline: format!("Fair question — here's how solid that call is: {receipt}"),
        slm_note: None,
        evidence,
        actions: Vec::new(),
        visuals: vec![gauge],
        follow_ups: vec![
            "Break that down in more detail".into(),
            "Which hours of the day am I most focused vs distracted?".into(),
            "What is the single best change I should make?".into(),
        ],
    }
}

/// Goes one layer deeper on the previous turn instead of repeating the same summary.
fn build_drilldown_response(d: &TwinDigest, prev_lens: QueryLens) -> AnalysisResponse {
    let conf_pct = (d.confidence * 100.0).round() as u8;
    match prev_lens {
        QueryLens::TimeWaste => {
            let mut evidence = Vec::new();
            if !d.top_checked_sites.is_empty() {
                let list: Vec<String> = d.top_checked_sites.iter().map(|(s, c)| format!("{s} ({c}×)")).collect();
                evidence.push(format!("Where rapid <30s re-checks cluster: {}.", list.join(", ")));
            }
            if !d.switch_triggers.is_empty() {
                let sw: Vec<String> = d
                    .switch_triggers
                    .iter()
                    .map(|t| format!("{} → {} ({}×)", t.from, t.to, t.count))
                    .collect();
                evidence.push(format!("Exact deep-to-drift switch reflexes (<60s): {}.", sw.join(" · ")));
            }
            for w in d.windows.iter().filter(|w| w.attended_secs >= 15.0) {
                evidence.push(format!(
                    "{}: {} total ({}% deep · {}% passive drift).",
                    w.label,
                    fmt_dur(w.attended_secs),
                    pct(w.deep_secs, w.attended_secs),
                    pct(w.waste_secs, w.attended_secs)
                ));
            }
            if d.x_viewable_posts > 0 {
                evidence.push(format!(
                    "X Mirror detail: {} viewable posts, {:.0}% skimmed past in <1s.",
                    d.x_viewable_posts,
                    d.x_skim_share * 100.0
                ));
            }
            let headline = format!(
                "Going one level deeper on your attention leaks: your average single-place episode lasts **{}**, with **{}** `<30s` re-checks and peak drift during **{}**.",
                fmt_dur(d.avg_live_episode_secs),
                d.checks_count,
                d.peak_waste_window.unwrap_or("your active sessions")
            );
            AnalysisResponse {
                lens: QueryLens::TimeWaste,
                style: "report",
                diagnosis: "Deep Dive · Leak Mechanics & Triggers".into(),
                confidence_pct: conf_pct,
                headline,
                slm_note: Some("Short <30s app-switches fragment deep work even when raw social-media minutes stay low.".into()),
                evidence,
                actions: vec![
                    format!(
                        "Batch checks into 15m intervals to cut your {} rapid <30s re-checks in half.",
                        d.checks_count
                    ),
                ],
                visuals: d.build_visuals(QueryLens::FocusRhythm),
                follow_ups: vec![
                    "How do I fix my #1 switch trigger?".into(),
                    "What are my top deep-work apps?".into(),
                ],
            }
        }
        QueryLens::Persona => {
            let acts: Vec<String> = d
                .activities
                .iter()
                .take(4)
                .map(|(a, s, sh)| format!("{} {:.0}% ({})", a.name(), sh * 100.0, fmt_dur(*s)))
                .collect();
            let cats: Vec<String> = d
                .categories
                .iter()
                .filter(|(c, _, _)| *c != Category::Private)
                .take(5)
                .map(|(c, s, sh)| format!("{} {:.0}% ({})", c.name(), sh * 100.0, fmt_dur(*s)))
                .collect();
            let mut evidence = Vec::new();
            if !acts.is_empty() {
                evidence.push(format!("Observable activity mix: {}.", acts.join(" · ")));
            }
            if !cats.is_empty() {
                evidence.push(format!("Category footprint: {}.", cats.join(" · ")));
            }
            evidence.push(format!(
                "Output velocity: {:.0} keys/min when active, {} average episode length, {} full 3m+ breaks.",
                d.keys_per_active_min,
                fmt_dur(d.avg_live_episode_secs),
                d.breaks_count
            ));
            AnalysisResponse {
                lens: QueryLens::Persona,
                style: "report",
                diagnosis: "Deep Dive · Activity & Category DNA".into(),
                confidence_pct: conf_pct,
                headline: format!(
                    "Looking under the hood of your profile: across **{}** live episodes, you type at **{:.0} keys/min** and sustain **{}%** intentional work.",
                    d.live_episodes,
                    d.keys_per_active_min,
                    pct(d.deep_secs, d.total_attended_secs)
                ),
                slm_note: None,
                evidence,
                actions: Vec::new(),
                visuals: d.build_visuals(QueryLens::Overview),
                follow_ups: vec![
                    "What can I do to invest my time more efficiently?".into(),
                    "Where do I usually waste my time on?".into(),
                ],
            }
        }
        _ => {
            let anchor = d
                .top_deep_sources
                .first()
                .map(|s| s.name.as_str())
                .unwrap_or("your primary editor");
            let sink = d
                .top_waste_sources
                .first()
                .map(|s| s.name.as_str())
                .unwrap_or("social feeds");
            let prime = d.peak_focus_window.unwrap_or("your main focus window");
            AnalysisResponse {
                lens: QueryLens::Optimization,
                style: "report",
                diagnosis: "Deep Dive · Concrete Execution Protocol".into(),
                confidence_pct: conf_pct,
                headline: format!(
                    "Here is a concrete protocol built from your exact numbers: protect **{prime}** exclusively for **{anchor}**, hold blocks past **{}** before switching, and move **{sink}** outside deep windows.",
                    fmt_dur((d.focus_median_secs + 300.0).min(d.focus_longest_secs.max(900.0)))
                ),
                slm_note: None,
                evidence: vec![
                    format!("Proven ceiling: you already held {} uninterrupted — the gap is repeatability, not capability.", fmt_dur(d.focus_longest_secs)),
                    format!("Current friction: {} quick <30s re-checks break momentum before flow kicks in.", d.checks_count),
                ],
                actions: vec![
                    format!("Step 1: Start a 20m single-window sprint in `{anchor}` during {prime} with browser feed tabs closed."),
                    format!("Step 2: When you feel the urge to jump to `{sink}`, take a 2-minute real Break away from the screen instead."),
                ],
                visuals: d.build_visuals(QueryLens::Optimization),
                follow_ups: vec![
                    "Are you sure about that?".into(),
                    "Show me my top apps breakdown".into(),
                ],
            }
        }
    }
}

/// Directly answers a question about a specific app, domain, or Category ("what about Antigravity?").
fn build_entity_lookup_response(d: &TwinDigest, question: &str) -> Option<AnalysisResponse> {
    let q = question.to_ascii_lowercase();
    let conf_pct = (d.confidence * 100.0).round() as u8;

    if let Some((rank, src)) = d
        .all_sources
        .iter()
        .enumerate()
        .find(|(_, s)| s.name.len() >= 3 && q.contains(&s.name.to_ascii_lowercase()))
    {
        let waste_entry = d.top_waste_sources.iter().find(|s| s.name == src.name);
        let deep_entry = d.top_deep_sources.iter().find(|s| s.name == src.name);
        let role = if waste_entry.is_some() {
            "primarily a passive drift / time-sink source"
        } else if deep_entry.is_some() {
            "one of your core deep-work anchors"
        } else {
            "a utility / mixed-intent place"
        };
        let intent_str = src
            .primary_intent
            .map(|i| format!(" (dominant intent: **{}**)", i.name()))
            .unwrap_or_default();

        let headline = format!(
            "**{}** is **#{}** in your Twin: **{}** attended (**{:.0}%** of your {} total) across **{} episodes** — {role}{intent_str}.",
            src.name,
            rank + 1,
            fmt_dur(src.secs),
            src.share * 100.0,
            fmt_dur(d.total_attended_secs),
            src.episodes
        );
        let mut evidence = vec![
            format!(
                "Category: {} · {} episodes · {} quick <30s re-checks.",
                src.category.name(),
                src.episodes,
                src.checks
            ),
        ];
        if let Some(deep) = deep_entry {
            evidence.push(format!(
                "Intentional deep time on {}: {} ({:.0}% of total tracked time).",
                src.name,
                fmt_dur(deep.secs),
                deep.share * 100.0
            ));
        }
        if let Some(w) = waste_entry {
            evidence.push(format!(
                "Passive drift on {}: {} ({:.0}% of total tracked time).",
                src.name,
                fmt_dur(w.secs),
                w.share * 100.0
            ));
        }
        let max_s = d.all_sources.iter().take(5).map(|s| s.secs).fold(1.0_f64, f64::max);
        let compare_bars = json!({
            "type": "bars",
            "title": format!("{} vs. Your Top Places", src.name),
            "items": d.all_sources.iter().take(5).map(|s| json!({
                "label": s.name,
                "pct": ((s.secs / max_s) * 100.0).round().clamp(6.0, 100.0) as u64,
                "value_label": fmt_dur(s.secs),
                "meta": format!("{:.0}%", s.share * 100.0),
                "tone": if s.name == src.name { "warm" } else { "accent" },
            })).collect::<Vec<_>>()
        });
        return Some(AnalysisResponse {
            lens: QueryLens::Overview,
            style: "report",
            diagnosis: format!("Place Spotlight · {}", src.name),
            confidence_pct: conf_pct,
            headline,
            slm_note: None,
            evidence,
            actions: Vec::new(),
            visuals: vec![compare_bars],
            follow_ups: vec![
                "Where do I usually waste my time on?".into(),
                "How can I invest my time more efficiently?".into(),
            ],
        });
    }

    if let Some((cat, secs, share)) = d
        .categories
        .iter()
        .find(|(c, _, _)| c.name().len() >= 4 && q.contains(&c.name().to_ascii_lowercase()))
    {
        let headline = format!(
            "Category **{}** accounts for **{}** (**{:.0}%** of your {} tracked history).",
            cat.name(),
            fmt_dur(*secs),
            share * 100.0,
            fmt_dur(d.total_attended_secs)
        );
        return Some(AnalysisResponse {
            lens: QueryLens::Overview,
            style: "report",
            diagnosis: format!("Category Spotlight · {}", cat.name()),
            confidence_pct: conf_pct,
            headline,
            slm_note: None,
            evidence: vec![format!(
                "You can toggle `{}` on or off anytime under Settings → Site & App Categories.",
                cat.name()
            )],
            actions: Vec::new(),
            visuals: d.build_visuals(QueryLens::Overview),
            follow_ups: vec![
                "Where do I usually waste my time on?".into(),
                "What type of a person am I?".into(),
            ],
        });
    }

    None
}

fn last_lens_from_history(history: &[ChatTurn]) -> Option<QueryLens> {
    history.iter().rev().find_map(|turn| {
        let label = turn.lens.as_deref()?;
        QueryLens::ALL.iter().copied().find(|l| l.title().eq_ignore_ascii_case(label))
    })
}

fn is_follow_up_phrase(question: &str) -> bool {
    let q = question.to_ascii_lowercase();
    contains_any(
        &q,
        &[
            "that",
            "those",
            "them",
            "more about",
            "tell me more",
            "dig deeper",
            "explain",
            "why does",
            "why is",
            "how do i fix",
            "fix it",
            "first one",
            "second one",
            "compare",
            "schedule",
            "elaborate",
        ],
    )
}

fn build_follow_up_context(history: &[ChatTurn], question: &str) -> Option<String> {
    if history.is_empty() {
        return None;
    }
    let last_user = history.iter().rev().find(|t| t.role == "user").map(|t| t.content.as_str());
    let last_asst = history.iter().rev().find(|t| t.role == "assistant").map(|t| t.content.as_str());
    if !is_follow_up_phrase(question) && question.split_whitespace().count() > 5 {
        return None;
    }
    let mut parts = Vec::new();
    if let Some(u) = last_user {
        parts.push(u.chars().take(100).collect::<String>());
    }
    if let Some(a) = last_asst {
        parts.push(a.chars().take(160).collect::<String>());
    }
    if parts.is_empty() { None } else { Some(parts.join(" -> ")) }
}

fn route_question_with_history(
    decider: &dyn DecisionModel,
    question: &str,
    prev_lens: Option<QueryLens>,
) -> QueryLens {
    let q = question.to_ascii_lowercase();
    // Explicit pivot cues always win first (e.g. "how do I fix that?" after TimeWaste -> Optimization).
    if contains_any(
        &q,
        &[
            "waste", "wasting", "distract", "doomscroll", "procrastinat", "time sink",
            "lose time", "losing time", "leak", "bad habit", "scrolling", "cut down",
        ],
    ) {
        return QueryLens::TimeWaste;
    }
    if contains_any(
        &q,
        &[
            "invest", "efficient", "improve", "optimize", "better use", "more productive",
            "what can i do", "what should i do", "advice", "fix my", "fix it", "fix that",
            "reclaim", "save time", "schedule", "blind spot", "how do i",
        ],
    ) {
        return QueryLens::Optimization;
    }
    if contains_any(
        &q,
        &[
            "focus", "attention", "stamina", "when am i", "best hour", "peak hour",
            "time of day", "rhythm", "break", "context switch", "at night", "morning",
            "afternoon", "evening", "trigger",
        ],
    ) {
        return QueryLens::FocusRhythm;
    }
    if contains_any(
        &q,
        &[
            "type of person", "type of a person", "kind of person", "who am i", "what am i",
            "describe me", "personality", "archetype", "my profile", "about me",
        ],
    ) {
        return QueryLens::Persona;
    }
    if contains_any(
        &q,
        &[
            "topic", "taste", "interest", "curious", "subject", "study",
            "reading about", "x mirror", "twitter", "on x",
        ],
    ) {
        return QueryLens::TopicsAndTaste;
    }
    // If the user says "tell me more", "why?", "explain that" after an earlier turn, stay in that lens!
    if let Some(prev) = prev_lens
        && is_follow_up_phrase(question)
    {
        return prev;
    }
    route_question(decider, question)
}

/// Routes a natural-language question to the right `QueryLens`: deterministic high-precision
/// phrase triggers first, falling back to calibrated SemIf classification via `decider`.
pub fn route_question(decider: &dyn DecisionModel, question: &str) -> QueryLens {
    let q = question.to_ascii_lowercase();
    if contains_any(
        &q,
        &[
            "waste",
            "wasting",
            "distract",
            "doomscroll",
            "procrastinat",
            "time sink",
            "lose time",
            "losing time",
            "leak",
            "bad habit",
            "scrolling",
        ],
    ) {
        return QueryLens::TimeWaste;
    }
    if contains_any(
        &q,
        &[
            "type of person",
            "type of a person",
            "kind of person",
            "who am i",
            "what am i",
            "describe me",
            "personality",
            "archetype",
            "my profile",
            "about me",
        ],
    ) {
        return QueryLens::Persona;
    }
    if contains_any(
        &q,
        &[
            "invest",
            "efficient",
            "improve",
            "optimize",
            "better use",
            "more productive",
            "what can i do",
            "what should i do",
            "advice",
            "fix my",
            "reclaim",
            "save time",
        ],
    ) {
        return QueryLens::Optimization;
    }
    if contains_any(
        &q,
        &[
            "focus",
            "attention",
            "stamina",
            "when am i",
            "best hour",
            "peak hour",
            "time of day",
            "rhythm",
            "break",
            "context switch",
        ],
    ) {
        return QueryLens::FocusRhythm;
    }
    if contains_any(
        &q,
        &[
            "topic",
            "taste",
            "interest",
            "curious",
            "subject",
            "study",
            "reading about",
            "x mirror",
            "twitter",
            "on x",
        ],
    ) {
        return QueryLens::TopicsAndTaste;
    }

    let options: Vec<&str> = QueryLens::ALL.iter().map(|l| l.option_description()).collect();
    let probs = decider.decide(
        question,
        "Which analytical lens best answers this user question about their tracked computer history?",
        &options,
    );
    probs
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .and_then(|(idx, _)| QueryLens::ALL.get(idx).copied())
        .unwrap_or(QueryLens::Overview)
}

fn score_hypotheses<'a>(
    decider: &dyn DecisionModel,
    digest: &TwinDigest,
    criterion: &str,
    candidates: &[(&'a str, &'a str)],
) -> (&'a str, u8) {
    let evidence = digest.evidence_string();
    let options: Vec<&str> = candidates.iter().map(|(_, desc)| *desc).collect();
    let probs = decider.decide(&evidence, criterion, &options);
    let (best_idx, best_p) = probs
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, &p)| (i, p))
        .unwrap_or((0, 0.5));
    let blended = ((best_p as f64) * 0.65 + digest.confidence * 0.35).clamp(0.15, 0.99);
    (candidates[best_idx].0, (blended * 100.0).round() as u8)
}

/// Uses a calibrated SemIf decision (`decider.decide`) to pick the single sharpest
/// data-bound takeaway sentence for the user's question — fast (~130 ms) and 100%
/// immune to number-swapping or entity hallucination.
fn select_slm_takeaway(
    decider: &dyn DecisionModel,
    d: &TwinDigest,
    lens: QueryLens,
    question: &str,
) -> Option<String> {
    let deep_pct = pct(d.deep_secs, d.total_attended_secs);
    let waste_pct = pct(d.waste_secs, d.total_attended_secs);
    let top_anchor = d
        .top_deep_sources
        .first()
        .map(|s| format!("{} ({})", s.name, fmt_dur(s.secs)))
        .unwrap_or_else(|| "deep work".into());
    let top_sink = d
        .top_waste_sources
        .first()
        .map(|s| format!("{} ({})", s.name, fmt_dur(s.secs)));

    let mut candidates = Vec::with_capacity(4);
    if let Some(sink) = &top_sink {
        candidates.push(format!(
            "Your primary attention leak is {sink} inside {} ({waste_pct}%) total passive drift vs. {} ({deep_pct}%) intentional work.",
            fmt_dur(d.waste_secs),
            fmt_dur(d.deep_secs)
        ));
    } else {
        candidates.push(format!(
            "Passive feed waste is minimal ({waste_pct}% of {}); your main friction is rapid switching ({} quick <30s re-checks).",
            fmt_dur(d.total_attended_secs),
            d.checks_count
        ));
    }
    candidates.push(format!(
        "Your strongest craft anchor is {top_anchor}, while half your runs end by {} despite a proven {} peak focus block.",
        fmt_dur(d.focus_median_secs),
        fmt_dur(d.focus_longest_secs)
    ));
    if let Some(win) = d.peak_focus_window {
        candidates.push(format!(
            "Your highest-yield prime window is {win}; locking out feeds and rapid checks during that block gives your biggest return."
        ));
    }
    if let Some((topic, secs, _)) = d.topics.first() {
        candidates.push(format!(
            "Across {} tracked time, your strongest subject pull is {topic} ({}) paired with {:.0} keys/min active output.",
            fmt_dur(d.total_attended_secs),
            fmt_dur(*secs),
            d.keys_per_active_min
        ));
    }
    if candidates.is_empty() {
        return None;
    }
    let state = format!(
        "user_question=\"{}\" lens={} {}",
        question.chars().take(160).collect::<String>(),
        lens.title(),
        d.evidence_string()
    );
    let opts: Vec<&str> = candidates.iter().map(String::as_str).collect();
    let probs = decider.decide(
        &state,
        "Which single verified takeaway sentence most directly and usefully answers the user's question?",
        &opts,
    );
    let best_idx = probs
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0);
    candidates.into_iter().nth(best_idx)
}

fn build_waste_response(decider: &dyn DecisionModel, d: &TwinDigest) -> AnalysisResponse {
    let candidates = [
        (
            "Passive Feed & Short-Clip Drift",
            "Passive Feed & Short-Clip Drift: significant time lost to FeedSkimming, social timelines, or short clips without deep reading",
        ),
        (
            "Compulsive Micro-Checking Loop",
            "Compulsive Micro-Checking Loop: repeated <30s return checks to the same social/chat sites within 10 minutes fragmenting focus",
        ),
        (
            "Mid-Work Context-Switch Escape",
            "Mid-Work Context-Switch Escape: jumping straight from Work/Coding apps into Social or Entertainment during active sessions",
        ),
        (
            "Fragmented Tab & App Hopping",
            "Fragmented Tab & App Hopping: low median focus runs and rapid switching across miscellaneous pages without sustained dwell",
        ),
        (
            "Low-Leak High-Discipline Baseline",
            "Low-Leak High-Discipline Baseline: minimal passive waste (<10%), low check loops, and high share of intentional work/study",
        ),
    ];
    let (slm_diag, conf_pct) = score_hypotheses(
        decider,
        d,
        "Which primary time-waste pattern best explains the user's tracked metrics?",
        &candidates,
    );

    let waste_pct = pct(d.waste_secs, d.total_attended_secs);
    let diagnosis = if d.waste_secs < 60.0 && d.checks_count <= 2 && waste_pct < 10 {
        "Low-Leak High-Discipline Baseline"
    } else {
        slm_diag
    };

    let headline = if let Some(top) = d.top_waste_sources.first() {
        if d.waste_secs >= 60.0 || waste_pct >= 8 {
            format!(
                "You lose {} ({}% of your {} tracked time) to low-intent drift — led by {} ({}, {} episode{}{}).",
                fmt_dur(d.waste_secs),
                waste_pct,
                fmt_dur(d.total_attended_secs),
                top.name,
                fmt_dur(top.secs),
                top.episodes,
                if top.episodes == 1 { "" } else { "s" },
                if top.checks > 0 {
                    format!(", {} quick <30s re-check{}", top.checks, if top.checks == 1 { "" } else { "s" })
                } else {
                    String::new()
                }
            )
        } else {
            format!(
                "Your passive time waste is low ({} · {}% of {}); your closest friction point is {} ({}{}).",
                fmt_dur(d.waste_secs),
                waste_pct,
                fmt_dur(d.total_attended_secs),
                top.name,
                fmt_dur(top.secs),
                if top.checks > 0 {
                    format!(", {} quick check{}", top.checks, if top.checks == 1 { "" } else { "s" })
                } else {
                    String::new()
                }
            )
        }
    } else {
        format!(
            "Almost none of your {} tracked history is passive waste ({}% FeedSkimming, {} quick re-check{}).",
            fmt_dur(d.total_attended_secs),
            waste_pct,
            d.checks_count,
            if d.checks_count == 1 { "" } else { "s" }
        )
    };

    let mut evidence = Vec::new();
    if !d.top_waste_sources.is_empty() {
        let list: Vec<String> = d
            .top_waste_sources
            .iter()
            .take(3)
            .map(|s| {
                let intent_str = s.primary_intent.map(|i| format!(" · {}", i.name())).unwrap_or_default();
                let chk = if s.checks > 0 {
                    format!(", {} check{}", s.checks, if s.checks == 1 { "" } else { "s" })
                } else {
                    String::new()
                };
                format!("{} — {} ({:.0}%{}{})", s.name, fmt_dur(s.secs), s.share * 100.0, intent_str, chk)
            })
            .collect();
        evidence.push(format!("Top time sinks: {}.", list.join("; ")));
    }
    if let Some((_, skim_secs, skim_share)) = d.intents.iter().find(|(i, _, _)| *i == Intent::FeedSkimming) {
        evidence.push(format!(
            "Passive FeedSkimming accounts for {} ({:.0}% of classified Task Intent time).",
            fmt_dur(*skim_secs),
            skim_share * 100.0
        ));
    }
    if d.checks_count > 0 {
        let sites: Vec<String> = d.top_checked_sites.iter().map(|(s, n)| format!("{s} ({n}×)")).collect();
        evidence.push(format!(
            "Compulsive <30s re-checks: {} total{}.",
            d.checks_count,
            if sites.is_empty() { String::new() } else { format!(" — {}", sites.join(", ")) }
        ));
    }
    if let Some(sw) = d.switch_triggers.first() {
        evidence.push(format!(
            "Biggest focus interrupt: jumping straight from {} → {} ({}× within 60s).",
            sw.from, sw.to, sw.count
        ));
    }
    if let Some(win) = d.peak_waste_window {
        evidence.push(format!("Time-of-day vulnerability: highest distraction share occurs in {win}."));
    }
    if d.x_viewable_posts > 0 {
        evidence.push(format!(
            "On X: {} posts held your view, while {:.0}% of feed items were skimmed past in <1s.",
            d.x_viewable_posts,
            d.x_skim_share * 100.0
        ));
    }
    if evidence.is_empty() {
        evidence.push(format!(
            "Deep/intentional work covers {} ({}%) out of {} total attended time.",
            fmt_dur(d.deep_secs),
            pct(d.deep_secs, d.total_attended_secs),
            fmt_dur(d.total_attended_secs)
        ));
    }

    let mut actions = Vec::new();
    if let Some(top) = d.top_waste_sources.first()
        && (d.waste_secs >= 120.0 || top.checks >= 2)
    {
        let reclaim = fmt_dur((d.waste_secs * 0.65).max(60.0));
        actions.push(format!(
            "Block or batch `{}` during {} — cutting two-thirds of current drift reclaims ~{} of clean focus.",
            top.name,
            d.peak_focus_window.unwrap_or("your main work block"),
            reclaim
        ));
    }
    if let Some(sw) = d.switch_triggers.first() {
        actions.push(format!(
            "Add a 10-second pause rule before leaving `{}` for `{}` — that single reflex caused {} broken run{}.",
            sw.from,
            sw.to,
            sw.count,
            if sw.count == 1 { "" } else { "s" }
        ));
    }
    if actions.is_empty() {
        actions.push(format!(
            "Your distraction floor is already tight; focus on stretching your median run ({}) closer to your best run ({}).",
            fmt_dur(d.focus_median_secs),
            fmt_dur(d.focus_longest_secs)
        ));
    }

    AnalysisResponse {
        lens: QueryLens::TimeWaste,
        style: "report",
        diagnosis: diagnosis.to_string(),
        confidence_pct: conf_pct,
        headline,
        slm_note: None,
        evidence,
        actions,
        visuals: Vec::new(),
        follow_ups: Vec::new(),
    }
}

fn build_persona_response(decider: &dyn DecisionModel, d: &TwinDigest) -> AnalysisResponse {
    let candidates = [
        (
            "Deep-Focus Systems Builder",
            "Deep-Focus Systems Builder: high share of Coding/Writing/Debugging in dev tools, active keyboard output, and sustained focus runs",
        ),
        (
            "Iterative Debugger & Problem-Solver",
            "Iterative Debugger & Problem-Solver: tight loops across code, terminal, API docs (DocsLookup), and technical search",
        ),
        (
            "Deep Researcher & Synthesizer",
            "Deep Researcher & Synthesizer: high DeepReading and Research share across articles, lectures, papers, and technical threads",
        ),
        (
            "High-Velocity Context Juggler",
            "High-Velocity Context Juggler: fast switching across many tools, chats, reviews, and browser tabs in short bursts",
        ),
        (
            "Balanced Maker–Explorer",
            "Balanced Maker–Explorer: strong hands-on creation paired with deliberate curiosity across external topics and media",
        ),
        (
            "Feed-Driven Media Consumer",
            "Feed-Driven Media Consumer: majority of tracked attention spent scrolling social timelines, videos, or entertainment streams",
        ),
    ];
    let (archetype, conf_pct) = score_hypotheses(
        decider,
        d,
        "Based strictly on this user's behavioural metrics,intents, and focus patterns, what type of computer user are they?",
        &candidates,
    );

    let top_cat = d
        .categories
        .iter()
        .find(|(c, _, _)| *c != Category::Private && *c != Category::Unclassified)
        .or_else(|| d.categories.first());
    let top_int = d.intents.first();
    let deep_pct = pct(d.deep_secs, d.total_attended_secs);

    let headline = match (top_cat, top_int) {
        (Some((cat, _, cat_sh)), Some((intent, _, int_sh))) => format!(
            "Your behaviour profile is **{archetype}**: {:.0}% of your time goes into {} (led by {} at {:.0}%), with {}% spent in intentional deep/active work vs. {}% passive drift.",
            cat_sh * 100.0,
            cat.name(),
            intent.name(),
            int_sh * 100.0,
            deep_pct,
            pct(d.waste_secs, d.total_attended_secs),
        ),
        _ => format!(
            "Your tracked pattern points to **{archetype}** across {} of observed computer time ({}% intentional vs. {}% passive).",
            fmt_dur(d.total_attended_secs),
            deep_pct,
            pct(d.waste_secs, d.total_attended_secs),
        ),
    };

    let mut evidence = Vec::new();
    let ints_str: Vec<String> = d
        .intents
        .iter()
        .take(4)
        .map(|(i, s, sh)| format!("{} {:.0}% ({})", i.name(), sh * 100.0, fmt_dur(*s)))
        .collect();
    if !ints_str.is_empty() {
        evidence.push(format!("Core operating modes: {}.", ints_str.join(" · ")));
    }
    if !d.top_deep_sources.is_empty() {
        let anchors: Vec<String> = d
            .top_deep_sources
            .iter()
            .take(3)
            .map(|s| format!("{} ({})", s.name, fmt_dur(s.secs)))
            .collect();
        evidence.push(format!("Primary craft anchors: {}.", anchors.join(", ")));
    }
    if !d.topics.is_empty() {
        let tops: Vec<String> = d
            .topics
            .iter()
            .take(4)
            .map(|(t, s, _)| format!("{t} ({})", fmt_dur(*s)))
            .collect();
        evidence.push(format!("Strongest subject gravity: {}.", tops.join(", ")));
    }
    evidence.push(format!(
        "Work style & pace: {} median focus block (best {}), {:.0} keys/min when active, {} quick site re-checks.",
        fmt_dur(d.focus_median_secs),
        fmt_dur(d.focus_longest_secs),
        d.keys_per_active_min,
        d.checks_count
    ));
    if let Some((rising, delta)) = &d.drift_rising {
        evidence.push(format!(
            "Recent shift: `{rising}` is up +{:.0}% in your last 28 days compared to your long-term baseline.",
            delta * 100.0
        ));
    }

    let blind_spot = if pct(d.waste_secs, d.total_attended_secs) >= 20 {
        format!(
            "Watch-out trait: passive feed drift ({}%) is eating into your maker blocks.",
            pct(d.waste_secs, d.total_attended_secs)
        )
    } else if d.avg_live_episode_secs > 0.0 && d.avg_live_episode_secs < 75.0 {
        format!(
            "Watch-out trait: high context-switching velocity (average episode is {}) fragments your deepest runs.",
            fmt_dur(d.avg_live_episode_secs)
        )
    } else if d.breaks_count == 0 && d.total_attended_secs >= 3600.0 {
        "Watch-out trait: you grind through long stretches with almost zero full 3-minute recovery breaks.".into()
    } else {
        format!(
            "Signature strength: your best sessions hit {} when you stay in one category uninterrupted.",
            fmt_dur(d.focus_longest_secs)
        )
    };

    AnalysisResponse {
        lens: QueryLens::Persona,
        style: "report",
        diagnosis: archetype.to_string(),
        confidence_pct: conf_pct,
        headline,
        slm_note: None,
        evidence,
        actions: vec![blind_spot],
        visuals: Vec::new(),
        follow_ups: Vec::new(),
    }
}

fn build_optimization_response(decider: &dyn DecisionModel, d: &TwinDigest) -> AnalysisResponse {
    let candidates = [
        (
            "Protect Peak Focus Window From Feed Drift",
            "Protect Peak Focus Window: highest ROI comes from blocking social/feed sites during the user's proven deep-work hours",
        ),
        (
            "Eliminate Rapid Re-Check Interruptions",
            "Eliminate Rapid Re-Check Interruptions: highest ROI comes from batching compulsive <30s site checks into fixed intervals",
        ),
        (
            "Lengthen Median Focus Blocks",
            "Lengthen Median Focus Blocks: user shows strong peak capacity (longest >> median), so defending the 10–15m switch point yields big gains",
        ),
        (
            "Batch Research & Docs Lookups",
            "Batch Research & Docs Lookups: reduce tab-hopping overhead between editor, search, and threads by queuing lookups",
        ),
        (
            "Add Deliberate Recovery Breaks",
            "Add Deliberate Recovery Breaks: high deep-work ratio with few breaks risks fatigue; structured rest sustains output quality",
        ),
    ];
    let (lever, conf_pct) = score_hypotheses(
        decider,
        d,
        "Which single time-investment strategy gives this specific user the highest measurable return?",
        &candidates,
    );

    let deep_pct = pct(d.deep_secs, d.total_attended_secs);
    let waste_pct = pct(d.waste_secs, d.total_attended_secs);
    let gap_mins = ((d.focus_longest_secs - d.focus_median_secs).max(0.0) / 60.0).round() as u64;

    let headline = format!(
        "Your #1 high-ROI lever is **{lever}**: right now {}% ({}) of your time is high-value focus vs. {}% ({}) passive drift, and your median focus run ({}) sits {}m below your proven peak ({}).",
        deep_pct,
        fmt_dur(d.deep_secs),
        waste_pct,
        fmt_dur(d.waste_secs),
        fmt_dur(d.focus_median_secs),
        gap_mins,
        fmt_dur(d.focus_longest_secs),
    );

    let mut evidence = vec![format!(
        "Current allocation across {}: {} deep/productive ({}%) · {} passive/leak ({}%).",
        fmt_dur(d.total_attended_secs),
        fmt_dur(d.deep_secs),
        deep_pct,
        fmt_dur(d.waste_secs),
        waste_pct
    )];
    if let Some(peak) = d.peak_focus_window {
        evidence.push(format!("Proven biological prime window: {peak} produces your highest deep-work output."));
    }
    if let Some(leak_w) = d.peak_waste_window {
        evidence.push(format!("Highest energy/attention leak window: {leak_w}."));
    }
    if d.focus_longest_secs > d.focus_median_secs * 1.5 && d.focus_longest_secs >= 180.0 {
        evidence.push(format!(
            "Capacity gap: you already proved you can hold focus for {}, yet half your runs end by {}.",
            fmt_dur(d.focus_longest_secs),
            fmt_dur(d.focus_median_secs)
        ));
    }

    let mut actions = Vec::new();
    // Action 1: Defend peak window
    if let Some(peak) = d.peak_focus_window {
        let top_anchor = d
            .top_deep_sources
            .first()
            .map(|s| s.name.as_str())
            .unwrap_or("your core editor/work app");
        actions.push(format!(
            "Lock {} strictly for `{}` and deep tasks — zero inbox or feed tabs open during that window.",
            peak, top_anchor
        ));
    }
    // Action 2: Plug exact leak or stretch median block
    if let Some(sink) = d.top_waste_sources.first()
        && (d.waste_secs >= 90.0 || sink.checks >= 2)
    {
        actions.push(format!(
            "Cap `{}` (currently {}, {} checks) to two deliberate 10m check-ins outside work blocks to reclaim ~{}.",
            sink.name,
            fmt_dur(sink.secs),
            sink.checks,
            fmt_dur((d.waste_secs * 0.7).max(60.0))
        ));
    } else {
        let next_target = fmt_dur((d.focus_median_secs + 600.0).min(d.focus_longest_secs.max(1200.0)));
        actions.push(format!(
            "Push your default focus block from {} → {} before allowing any app/category switch.",
            fmt_dur(d.focus_median_secs),
            next_target
        ));
    }
    // Action 3: Recovery or switch trigger
    if let Some(sw) = d.switch_triggers.first() {
        actions.push(format!(
            "Replace the `{}` → `{}` reflex ({}×) with a real 3-minute step-away Break when stuck on a hard problem.",
            sw.from, sw.to, sw.count
        ));
    } else if d.breaks_count == 0 && d.deep_secs >= 2700.0 {
        actions.push(
            "Take a real 3–5m screen-off Break every ~45m — you currently have 0 recorded Breaks despite sustained screen time."
                .into(),
        );
    } else {
        actions.push(
            "Mute noisy or off-the-clock classes in the Settings tab if you want your Twin focused purely on work & study."
                .into(),
        );
    }

    AnalysisResponse {
        lens: QueryLens::Optimization,
        style: "report",
        diagnosis: lever.to_string(),
        confidence_pct: conf_pct,
        headline,
        slm_note: None,
        evidence,
        actions,
        visuals: Vec::new(),
        follow_ups: Vec::new(),
    }
}

fn build_rhythm_response(decider: &dyn DecisionModel, d: &TwinDigest) -> AnalysisResponse {
    let candidates = [
        (
            "Sustained Deep-Block Rhythm",
            "Sustained Deep-Block Rhythm: solid focus runs with clean recovery breaks and clear peak hours",
        ),
        (
            "Burst-and-Switch Rhythm",
            "Burst-and-Switch Rhythm: short intense bursts punctuated by frequent app/tab switches and quick checks",
        ),
        (
            "Unbroken Marathon Grinding",
            "Unbroken Marathon Grinding: long attended time with very few breaks, risking late-session drift",
        ),
        (
            "Late-Shifted Focus Pattern",
            "Late-Shifted Focus Pattern: heaviest activity and focus concentrated in Evening or Late Night hours",
        ),
    ];
    let (diag, conf_pct) = score_hypotheses(
        decider,
        d,
        "Which focus and daily rhythm pattern best describes this user's tracked sessions?",
        &candidates,
    );

    let headline = format!(
        "Your focus rhythm is **{diag}**: median uninterrupted run is **{}**, longest run is **{}**, with **{}** full breaks and **{}** quick site re-checks.",
        fmt_dur(d.focus_median_secs),
        fmt_dur(d.focus_longest_secs),
        d.breaks_count,
        d.checks_count,
    );

    let mut evidence: Vec<String> = d
        .windows
        .iter()
        .filter(|w| w.attended_secs >= 15.0)
        .map(|w| {
            format!(
                "{}: {} attended ({}% deep, {}% passive)",
                w.label,
                fmt_dur(w.attended_secs),
                pct(w.deep_secs, w.attended_secs),
                pct(w.waste_secs, w.attended_secs)
            )
        })
        .collect();
    if d.avg_live_episode_secs > 0.0 {
        evidence.push(format!(
            "Average single-place Episode length: {} across {} live episodes ({:.0} keys/min).",
            fmt_dur(d.avg_live_episode_secs),
            d.live_episodes,
            d.keys_per_active_min
        ));
    }

    let action = match d.peak_focus_window {
        Some(win) => format!(
            "Schedule your hardest engineering/writing problems inside {win}, where your deep-work yield is highest."
        ),
        None => format!(
            "Aim for one uninterrupted 25m single-category block to beat your current {} longest run.",
            fmt_dur(d.focus_longest_secs)
        ),
    };

    AnalysisResponse {
        lens: QueryLens::FocusRhythm,
        style: "report",
        diagnosis: diag.to_string(),
        confidence_pct: conf_pct,
        headline,
        slm_note: None,
        evidence,
        actions: vec![action],
        visuals: Vec::new(),
        follow_ups: Vec::new(),
    }
}

fn build_taste_response(decider: &dyn DecisionModel, d: &TwinDigest) -> AnalysisResponse {
    let candidates = [
        (
            "Technical Specialist Gravity",
            "Technical Specialist Gravity: concentrated deeply around software engineering, systems, AI, and technical docs",
        ),
        (
            "Broad Cross-Domain Polymath",
            "Broad Cross-Domain Polymath: attention spread across multiple distinct topics, news, learning, and culture",
        ),
        (
            "Hands-On Practitioner First",
            "Hands-On Practitioner First: learns primarily by building in native tools and docs rather than passive media",
        ),
        (
            "Social & Real-Time Pulse Watcher",
            "Social & Real-Time Pulse Watcher: strong engagement with live feeds, X Mirror topics, and fast-moving threads",
        ),
    ];
    let (diag, conf_pct) = score_hypotheses(
        decider,
        d,
        "What curiosity and taste profile best matches this user's tracked topics and sources?",
        &candidates,
    );

    let top_topics_str: Vec<String> = d
        .topics
        .iter()
        .take(5)
        .map(|(t, s, sh)| format!("{t} ({} · {:.0}%)", fmt_dur(*s), sh * 100.0))
        .collect();

    let headline = if !top_topics_str.is_empty() {
        format!(
            "Your curiosity map reflects **{diag}**, anchored by: {}.",
            top_topics_str.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        )
    } else {
        format!(
            "Your taste profile reflects **{diag}** across {} of native app and browsing activity (browse titled articles/videos with the extension connected to populate granular Topics).",
            fmt_dur(d.total_attended_secs)
        )
    };

    let mut evidence = Vec::new();
    if !top_topics_str.is_empty() {
        evidence.push(format!("Top web Topics by attended time: {}.", top_topics_str.join("; ")));
    }
    let cats: Vec<String> = d
        .categories
        .iter()
        .filter(|(c, _, _)| *c != Category::Private)
        .take(5)
        .map(|(c, s, sh)| format!("{} {:.0}% ({})", c.name(), sh * 100.0, fmt_dur(*s)))
        .collect();
    if !cats.is_empty() {
        evidence.push(format!("Category distribution: {}.", cats.join(" · ")));
    }
    if d.x_viewable_posts > 0 {
        evidence.push(format!(
            "X Mirror ({} viewable posts, {:.0}% skimmed): top X topics are {}.",
            d.x_viewable_posts,
            d.x_skim_share * 100.0,
            if d.x_top_topics.is_empty() { "building confidence".into() } else { d.x_top_topics.join(", ") }
        ));
    }

    AnalysisResponse {
        lens: QueryLens::TopicsAndTaste,
        style: "report",
        diagnosis: diag.to_string(),
        confidence_pct: conf_pct,
        headline,
        slm_note: None,
        evidence,
        actions: Vec::new(),
        visuals: Vec::new(),
        follow_ups: Vec::new(),
    }
}

fn build_overview_response(decider: &dyn DecisionModel, d: &TwinDigest) -> AnalysisResponse {
    let persona = build_persona_response(decider, d);
    let headline = format!(
        "Across **{}** of tracked time ({} today, {} episodes across {} day{}), **{}%** went to intentional deep/active work and **{}%** to passive drift — profile: **{}**.",
        fmt_dur(d.total_attended_secs),
        fmt_dur(d.today_attended_secs),
        d.live_episodes + d.backfill_episodes,
        d.active_days.max(1),
        if d.active_days == 1 { "" } else { "s" },
        pct(d.deep_secs, d.total_attended_secs),
        pct(d.waste_secs, d.total_attended_secs),
        persona.diagnosis,
    );

    let mut evidence = persona.evidence;
    if let Some(leak) = d.top_waste_sources.first()
        && d.waste_secs >= 30.0
    {
        evidence.push(format!(
            "Biggest time sink so far: {} ({}, {} checks).",
            leak.name,
            fmt_dur(leak.secs),
            leak.checks
        ));
    }

    AnalysisResponse {
        lens: QueryLens::Overview,
        style: "report",
        diagnosis: persona.diagnosis,
        confidence_pct: persona.confidence_pct,
        headline,
        slm_note: None,
        evidence,
        actions: persona.actions,
        visuals: Vec::new(),
        follow_ups: Vec::new(),
    }
}

/// Checks if the user asked about a specific app, domain, Category, or Intent in their data.
fn find_entity_spotlight(d: &TwinDigest, question: &str) -> Option<String> {
    let q = question.to_ascii_lowercase();
    for src in &d.all_sources {
        let key = src.name.to_ascii_lowercase();
        if key.len() >= 3 && q.contains(&key) {
            let intent_note = src.primary_intent.map(|i| format!(", primary intent: {}", i.name())).unwrap_or_default();
            return Some(format!(
                "Direct match for `{}`: {} attended ({:.0}% of total) across {} episodes, {} quick re-checks{}.",
                src.name,
                fmt_dur(src.secs),
                src.share * 100.0,
                src.episodes,
                src.checks,
                intent_note
            ));
        }
    }
    for (cat, secs, share) in &d.categories {
        let key = cat.name().to_ascii_lowercase();
        if key.len() >= 4 && q.contains(&key) {
            return Some(format!(
                "Category `{}`: {} attended ({:.0}% of your tracked total).",
                cat.name(),
                fmt_dur(*secs),
                share * 100.0
            ));
        }
    }
    None
}

fn record_secs(r: &Record) -> f64 {
    match r.source {
        Source::Live => r.episode.metrics.attended.as_secs_f64(),
        Source::Backfill => BACKFILL_VISIT_SECS,
    }
}

fn is_waste_record(r: &Record, secs: f64) -> bool {
    if r.label.category == Category::Private {
        return false;
    }
    if matches!(&r.episode.kind, EpisodeKind::Active(p) if p.url.is_none() && p.app_name.eq_ignore_ascii_case("atoshi")) {
        return false;
    }
    let has_url = matches!(&r.episode.kind, EpisodeKind::Active(p) if p.url.is_some());
    let is_leisure_cat = matches!(
        r.label.category,
        Category::Social | Category::Entertainment | Category::Shopping
    );
    if r.intent == Some(Intent::FeedSkimming) {
        return has_url || is_leisure_cat;
    }
    if matches!(
        r.intent,
        Some(Intent::DeepReading | Intent::Debugging | Intent::CodeReview | Intent::DocsLookup | Intent::Writing)
    ) {
        return false;
    }
    match r.label.category {
        Category::Social => {
            matches!(r.label.content_type, ContentType::Feed | ContentType::Short | ContentType::Other) || secs < 45.0
        }
        Category::Entertainment => matches!(r.label.content_type, ContentType::Feed | ContentType::Short) || secs < 90.0,
        Category::Shopping => r.intent == Some(Intent::Shopping) && secs < 120.0,
        _ => has_url && matches!(r.label.content_type, ContentType::Short),
    }
}

fn is_deep_record(r: &Record, secs: f64) -> bool {
    if r.label.category == Category::Private {
        return false;
    }
    if matches!(
        r.intent,
        Some(Intent::Debugging | Intent::CodeReview | Intent::DocsLookup | Intent::DeepReading | Intent::Writing)
    ) {
        return true;
    }
    matches!(r.label.category, Category::Work | Category::Learning | Category::Reference | Category::AI) && secs >= 15.0
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn pct(part: f64, whole: f64) -> u64 {
    pct_f64(part, whole).round() as u64
}

fn pct_f64(part: f64, whole: f64) -> f64 {
    if whole <= 0.0 { 0.0 } else { ((part / whole) * 100.0).clamp(0.0, 100.0) }
}

pub fn fmt_dur(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => {
            let (m, rem) = (s / 60, s % 60);
            if rem == 0 { format!("{m}m") } else { format!("{m}m {rem:02}s") }
        }
        _ => format!("{}h {:02}m", s / 3600, (s % 3600) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episode::{Episode, Metrics, Place};
    use crate::labels::Label;
    use std::time::UNIX_EPOCH;

    struct StubDecider;
    impl DecisionModel for StubDecider {
        fn decide(&self, _state: &str, _question: &str, options: &[&str]) -> Vec<f32> {
            if options.is_empty() {
                return Vec::new();
            }
            let mut out = vec![0.05 / (options.len().saturating_sub(1).max(1) as f32); options.len()];
            out[0] = 0.95;
            out
        }
    }

    fn make_rec(start: u64, secs: u64, app: &str, url: Option<&str>, cat: Category, ct: ContentType, intent: Intent, keys: u64) -> Record {
        Record {
            episode: Episode {
                start: UNIX_EPOCH + Duration::from_secs(start),
                end: UNIX_EPOCH + Duration::from_secs(start + secs),
                kind: EpisodeKind::Active(Place {
                    app_id: app.into(),
                    app_name: app.into(),
                    title: Some("Session".into()),
                    url: url.map(String::from),
                }),
                continued: false,
                metrics: Metrics { attended: Duration::from_secs(secs), keys, ..Metrics::default() },
            },
            label: Label { category: cat, content_type: ct, activity: Some(Activity::Coding) },
            topic: Some("/Computers & Electronics/Programming".into()),
            intent: Some(intent),
            source: Source::Live,
        }
    }

    #[test]
    fn digest_and_question_analysis_produce_deterministic_personalized_numbers() {
        let now_s = 1_800_010_000;
        let records = vec![
            make_rec(now_s - 3600, 1800, "Cursor", None, Category::Work, ContentType::Code, Intent::Writing, 420),
            make_rec(now_s - 1780, 600, "Brave", Some("https://x.com/home"), Category::Social, ContentType::Feed, Intent::FeedSkimming, 0),
            make_rec(now_s - 1150, 500, "Brave", Some("https://www.youtube.com/watch?v=lec1"), Category::Learning, ContentType::Video, Intent::DeepReading, 5),
            make_rec(now_s - 620, 20, "Brave", Some("https://x.com/home"), Category::Social, ContentType::Feed, Intent::FeedSkimming, 0),
        ];
        let digest = TwinDigest::build(&records, &[], UNIX_EPOCH + Duration::from_secs(now_s), View::Now, &|_| 15);
        assert_eq!(digest.total_attended_secs as u64, 2920);
        assert_eq!(digest.waste_secs as u64, 620, "YouTube DeepReading lecture must NOT count as waste");
        assert_eq!(digest.deep_secs as u64, 2300);
        assert_eq!(digest.checks_count, 1);
        assert_eq!(digest.switch_triggers.len(), 2);
        assert!(digest.switch_triggers.iter().any(|t| t.from == "Cursor" && t.to == "x.com"));
        assert!(digest.switch_triggers.iter().any(|t| t.from == "youtube.com" && t.to == "x.com"));

        let waste_ans = analyze_question(&StubDecider, &digest, "where do I usually waste my time on?");
        assert_eq!(waste_ans.lens, QueryLens::TimeWaste);
        assert!(waste_ans.headline.contains("10m 20s") && waste_ans.headline.contains("x.com"), "{}", waste_ans.headline);

        let persona_ans = analyze_question(&StubDecider, &digest, "what type of a person am I?");
        assert_eq!(persona_ans.lens, QueryLens::Persona);
        assert!(persona_ans.headline.contains("Work") && persona_ans.headline.contains("79%"), "{}", persona_ans.headline);

        let opt_ans = analyze_question(&StubDecider, &digest, "what can I do to invest my time more efficiently?");
        assert_eq!(opt_ans.lens, QueryLens::Optimization);
        assert!(!opt_ans.actions.is_empty());
    }

    #[test]
    fn native_dev_tools_with_frequent_switches_are_never_mislabeled_as_waste_sinks() {
        let now_s = 1_800_050_000;
        let records = vec![
            make_rec(now_s - 900, 120, "Terminal", None, Category::Unclassified, ContentType::Other, Intent::Writing, 90),
            make_rec(now_s - 770, 20, "atoshi", None, Category::Unclassified, ContentType::Other, Intent::FeedSkimming, 0),
            make_rec(now_s - 740, 15, "Terminal", None, Category::Unclassified, ContentType::Other, Intent::Writing, 12),
            make_rec(now_s - 710, 18, "Terminal", None, Category::Unclassified, ContentType::Other, Intent::Writing, 15),
            make_rec(now_s - 650, 240, "Brave", Some("https://x.com/home"), Category::Social, ContentType::Feed, Intent::FeedSkimming, 0),
        ];
        let digest = TwinDigest::build(&records, &[], UNIX_EPOCH + Duration::from_secs(now_s), View::Now, &|_| 22);
        assert_eq!(digest.waste_secs as u64, 240);
        assert_eq!(digest.top_waste_sources.len(), 1);
        assert_eq!(digest.top_waste_sources[0].name, "x.com");
    }

    #[test]
    fn visuals_follow_ups_and_privacy_scrubbed_dossier_work_across_turns() {
        let now_s = 1_800_060_000;
        let records = vec![
            make_rec(now_s - 3000, 1500, "Cursor", None, Category::Work, ContentType::Code, Intent::Writing, 300),
            make_rec(now_s - 1400, 420, "Brave", Some("https://x.com/home"), Category::Social, ContentType::Feed, Intent::FeedSkimming, 0),
            make_rec(now_s - 900, 180, "Brave", Some("https://secret-health.example/private"), Category::Private, ContentType::Article, Intent::DeepReading, 0),
        ];
        let digest = TwinDigest::build(&records, &[], UNIX_EPOCH + Duration::from_secs(now_s), View::Now, &|_| 14);
        let dossier = digest.llm_context_block();
        assert!(dossier.contains("Cursor") && dossier.contains("x.com"));
        assert!(!dossier.contains("secret-health") && !dossier.contains("Private"));

        let first = analyze_question(&StubDecider, &digest, "where do I waste time?");
        assert!(!first.visuals.is_empty());
        assert!(!first.follow_ups.is_empty());

        let history = vec![
            ChatTurn { role: "user".into(), content: "where do I waste time?".into(), ..ChatTurn::default() },
            ChatTurn {
                role: "assistant".into(),
                content: first.headline.clone(),
                lens: Some(first.lens.title().into()),
                diagnosis: Some(first.diagnosis.clone()),
                evidence: first.evidence.clone(),
                actions: first.actions.clone(),
            },
            ChatTurn { role: "user".into(), content: "what type of a person am I?".into(), ..ChatTurn::default() },
            ChatTurn {
                role: "assistant".into(),
                content: "Your behaviour profile is Balanced Maker–Explorer.".into(),
                lens: Some(QueryLens::Persona.title().into()),
                diagnosis: Some("Balanced Maker–Explorer".into()),
                evidence: vec!["Core operating modes: Writing 78%.".into()],
                actions: vec!["Block or batch `x.com` during Afternoon (12–18) — cutting drift reclaims ~4m.".into()],
            },
        ];

        // 1. Exact ordinal prompt recall ("what was my second prompt?")
        let recall2 = analyze_question_with_history(&StubDecider, &digest, "what was my second prompt?", &history);
        assert_eq!(recall2.style, "chat");
        assert!(recall2.visuals.is_empty());
        assert!(recall2.headline.contains("what type of a person am I?"), "{}", recall2.headline);

        // 2. Conversation recap
        let recap = analyze_question_with_history(&StubDecider, &digest, "recap our conversation", &history);
        assert_eq!(recap.style, "chat");
        assert_eq!(recap.evidence.len(), 2);

        // 3. Targeted follow-up on a specific numbered action ("how do I do #1?")
        let zoom1 = analyze_question_with_history(&StubDecider, &digest, "how do I do #1?", &history);
        assert_eq!(zoom1.style, "chat");
        assert!(zoom1.headline.contains("x.com"), "{}", zoom1.headline);
        assert!(!zoom1.actions.is_empty());

        // 4. Constraint pivot / pushback ("I don't want to block x.com, give me something lighter")
        let pivot = analyze_question_with_history(
            &StubDecider,
            &digest,
            "I don't want to block x.com, give me something lighter",
            &history,
        );
        assert_eq!(pivot.style, "chat");
        assert!(pivot.diagnosis.contains("Adapted"), "{}", pivot.diagnosis);
        assert!(!pivot.actions.is_empty());

        // 5. Concise 1-sentence summary ("summarize that in one sentence")
        let tldr = analyze_question_with_history(&StubDecider, &digest, "summarize that in one sentence", &history);
        assert_eq!(tldr.style, "chat");
        assert!(tldr.visuals.is_empty());
        assert!(tldr.headline.contains("TL;DR"), "{}", tldr.headline);

        // 6. Targeted zoom on a specific metric ("what do you mean by quick checks?")
        let checks = analyze_question_with_history(&StubDecider, &digest, "what do you mean by quick checks?", &history);
        assert!(checks.diagnosis.contains("Quick Re-Checks"), "{}", checks.diagnosis);

        // 7. Skeptical pushback, greetings, ack, entity lookup, and off-topic
        let challenge = analyze_question_with_history(&StubDecider, &digest, "are you sure?", &history);
        assert_eq!(challenge.style, "chat");
        assert!(challenge.diagnosis.contains("Confidence Check"));

        let hi = analyze_question_with_history(&StubDecider, &digest, "hi", &history);
        assert_eq!(hi.style, "chat");
        assert!(hi.visuals.is_empty());

        let ack = analyze_question_with_history(&StubDecider, &digest, "thanks!", &history);
        assert_eq!(ack.style, "chat");
        assert!(ack.visuals.is_empty());

        let entity = analyze_question_with_history(&StubDecider, &digest, "what about Cursor?", &history);
        assert!(entity.diagnosis.contains("Cursor") && entity.headline.contains("Cursor"));

        let off = analyze_question_with_history(&StubDecider, &digest, "what's the weather today?", &history);
        assert_eq!(off.style, "chat");
        assert!(off.visuals.is_empty());

        // 8. Pasting a specific Evidence line and asking how to resolve it must NOT repeat Time-Leak Audit
        let late_fix = analyze_question_with_history(
            &StubDecider,
            &digest,
            "how to resolve this issue: Time-of-day vulnerability: highest distraction share occurs in Late Night (00–06).",
            &history,
        );
        assert!(late_fix.diagnosis.contains("Resolving") && late_fix.diagnosis.contains("Late Night"), "{}", late_fix.diagnosis);
        assert!(late_fix.headline.contains("Late Night (00–06)"), "{}", late_fix.headline);
        assert!(late_fix.actions.len() >= 2);
        assert_eq!(truncate_words("Time-of-day vulnerability: highest distraction", 28), "Time-of-day vulnerability…");
    }
}
