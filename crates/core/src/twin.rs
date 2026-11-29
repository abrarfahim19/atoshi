//! The Twin's representation and the v0 Lenses. Everything shown or answered
//! reads from here. Terms: GLOSSARY.md (Twin, Confidence, Lens, Check).

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, SystemTime};

use crate::episode::EpisodeKind;
use crate::labels::{Activity, Category, ContentType, Intent, is_system_idle_app};
use crate::store::{Record, Source};

/// Evidence at which Confidence reaches one half.
pub const CONFIDENCE_K: f64 = 5.0;
/// A backfilled visit has no measured time; it counts as this much.
const BACKFILL_VISIT_SECS: f64 = 30.0;
/// A visit shorter than this to a site seen within `CHECK_WINDOW` is a Check.
const CHECK_UNDER: Duration = Duration::from_secs(30);
const CHECK_WINDOW: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// The last 28 days, 7-day half-life: who you are lately.
    Now,
    /// Everything, 90-day half-life: who you have been.
    LongTerm,
}

impl View {
    fn window(self) -> Option<Duration> {
        match self {
            View::Now => Some(Duration::from_secs(28 * 86_400)),
            View::LongTerm => None,
        }
    }

    fn half_life_days(self) -> f64 {
        match self {
            View::Now => 7.0,
            View::LongTerm => 90.0,
        }
    }
}

/// One node of the Twin's tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    /// Decayed Attended Time, in seconds.
    pub weight: f64,
    /// Decayed number of Episodes behind this node.
    pub evidence: f64,
    pub children: Vec<Node>,
}

impl Node {
    fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), weight: 0.0, evidence: 0.0, children: Vec::new() }
    }

    /// How sure the Twin is about this node, from the evidence behind it: in [0, 1).
    pub fn confidence(&self) -> f64 {
        confidence(self.evidence)
    }

    fn child(&mut self, name: &str) -> &mut Node {
        let index = match self.children.iter().position(|child| child.name == name) {
            Some(index) => index,
            None => {
                self.children.push(Node::new(name));
                self.children.len() - 1
            }
        };
        &mut self.children[index]
    }

    fn sort(&mut self) {
        self.children.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        self.children.iter_mut().for_each(Node::sort);
    }
}

pub fn confidence(evidence: f64) -> f64 {
    let evidence = evidence.max(0.0);
    evidence / (evidence + CONFIDENCE_K)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Focus {
    /// Runs of uninterrupted work in one Category, in seconds.
    pub median_run: f64,
    pub longest_run: f64,
    pub breaks: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Checks {
    pub count: usize,
    /// Sites by how often they were checked; local only (ADR 0002).
    pub sites: Vec<(String, usize)>,
}

/// The Twin as of `now`, in one View.
#[derive(Debug, Clone)]
pub struct Twin {
    pub view: View,
    /// You → Category → Topic → site.
    pub root: Node,
    pub category_shares: Vec<(Category, f64)>,
    pub content_type_shares: Vec<(ContentType, f64)>,
    pub intent_shares: Vec<(Intent, f64)>,
    pub activity_time: Vec<(Activity, f64)>,
    pub focus: Focus,
    pub checks: Checks,
}

impl Twin {
    pub fn build(records: &[Record], now: SystemTime, view: View) -> Self {
        let in_view: Vec<&Record> = records
            .iter()
            .filter(|record| view.window().is_none_or(|window| age(now, record) <= window))
            .collect();

        let mut root = Node::new("You");
        let mut categories: BTreeMap<Category, f64> = BTreeMap::new();
        let mut content_types: BTreeMap<ContentType, f64> = BTreeMap::new();
        let mut intents: BTreeMap<Intent, f64> = BTreeMap::new();
        let mut activities: BTreeMap<Activity, f64> = BTreeMap::new();
        for record in &in_view {
            match &record.episode.kind {
                EpisodeKind::Break => continue,
                EpisodeKind::Active(place) if is_system_idle_app(&place.app_id, &place.app_name) => continue,
                EpisodeKind::Active(_) => {}
            }
            let decay = 0.5f64.powf(age(now, record).as_secs_f64() / 86_400.0 / view.half_life_days());
            let weight = seconds(record) * decay;
            *categories.entry(record.label.category).or_default() += weight;
            *content_types.entry(record.label.content_type).or_default() += weight;
            if record.label.category != Category::Private
                && let Some(intent) = record.intent
            {
                *intents.entry(intent).or_default() += weight;
            }
            if let Some(activity) = record.label.activity {
                *activities.entry(activity).or_default() += weight;
            }
            let topic = record.topic.as_deref().map(topic_name).unwrap_or("Other");
            let path = [record.label.category.name(), topic, &site(record)];
            add(&mut root, &path, weight, decay);
        }
        root.sort();

        Self {
            view,
            root,
            category_shares: shares(categories),
            content_type_shares: shares(content_types),
            intent_shares: shares(intents),
            activity_time: activities.into_iter().collect(),
            focus: focus(&in_view),
            checks: checks(&in_view),
        }
    }
}

fn add(root: &mut Node, path: &[&str], weight: f64, evidence: f64) {
    root.weight += weight;
    root.evidence += evidence;
    let mut node = root;
    for name in path {
        node = node.child(name);
        node.weight += weight;
        node.evidence += evidence;
    }
}

fn age(now: SystemTime, record: &Record) -> Duration {
    now.duration_since(record.episode.start).unwrap_or_default()
}

fn seconds(record: &Record) -> f64 {
    match record.source {
        Source::Live => record.episode.metrics.attended.as_secs_f64(),
        Source::Backfill => BACKFILL_VISIT_SECS,
    }
}

fn topic_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The site of a page (host without `www.`), or the app's name.
pub fn site(record: &Record) -> String {
    match &record.episode.kind {
        EpisodeKind::Active(place) => match &place.url {
            Some(url) => url
                .split_once("://")
                .map(|(_, rest)| rest)
                .unwrap_or(url)
                .split(['/', '?', '#'])
                .next()
                .unwrap_or_default()
                .trim_start_matches("www.")
                .to_string(),
            None => place.app_name.clone(),
        },
        EpisodeKind::Break => "Break".to_string(),
    }
}

fn shares<K: Copy>(totals: BTreeMap<K, f64>) -> Vec<(K, f64)> {
    let sum: f64 = totals.values().sum();
    let mut shares: Vec<(K, f64)> =
        totals.into_iter().map(|(key, total)| (key, if sum > 0.0 { total / sum } else { 0.0 })).collect();
    shares.sort_by(|a, b| b.1.total_cmp(&a.1));
    shares
}

/// Focus runs: consecutive live Episodes in one Category, ended by a Break,
/// a Category switch or a gap of more than a minute.
fn focus(records: &[&Record]) -> Focus {
    let mut live: Vec<&Record> = records.iter().copied().filter(|r| r.source == Source::Live).collect();
    live.sort_by_key(|r| r.episode.start);
    let mut runs = Vec::new();
    let mut breaks = 0;
    let mut current: Option<(Category, SystemTime, f64)> = None;
    for record in live {
        if matches!(record.episode.kind, EpisodeKind::Break) {
            breaks += 1;
            runs.extend(current.take().map(|(_, _, length)| length));
            continue;
        }
        let gap = current
            .as_ref()
            .map(|(_, last_end, _)| record.episode.start.duration_since(*last_end).unwrap_or_default());
        match &mut current {
            Some((category, last_end, length))
                if *category == record.label.category && gap.is_some_and(|g| g <= Duration::from_secs(60)) =>
            {
                *length += record.episode.duration().as_secs_f64();
                *last_end = record.episode.end;
            }
            _ => {
                runs.extend(current.take().map(|(_, _, length)| length));
                current = Some((record.label.category, record.episode.end, record.episode.duration().as_secs_f64()));
            }
        }
    }
    runs.extend(current.map(|(_, _, length)| length));
    runs.sort_by(f64::total_cmp);
    Focus {
        median_run: runs.get(runs.len() / 2).copied().unwrap_or_default(),
        longest_run: runs.last().copied().unwrap_or_default(),
        breaks,
    }
}

/// Checks: short visits to a site that was already visited in the last ten minutes.
fn checks(records: &[&Record]) -> Checks {
    let mut live: Vec<&Record> = records
        .iter()
        .copied()
        .filter(|r| r.source == Source::Live && matches!(r.episode.kind, EpisodeKind::Active(_)))
        .collect();
    live.sort_by_key(|r| r.episode.start);
    let mut last_seen: HashMap<String, SystemTime> = HashMap::new();
    let mut per_site: HashMap<String, usize> = HashMap::new();
    for record in live {
        let site = site(record);
        let returning = last_seen
            .get(&site)
            .is_some_and(|seen| record.episode.start.duration_since(*seen).unwrap_or_default() <= CHECK_WINDOW);
        if returning && record.episode.duration() < CHECK_UNDER {
            *per_site.entry(site.clone()).or_default() += 1;
        }
        last_seen.insert(site, record.episode.end);
    }
    let mut sites: Vec<(String, usize)> = per_site.into_iter().collect();
    sites.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Checks { count: sites.iter().map(|(_, n)| n).sum(), sites }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episode::{Episode, Metrics, Place};
    use crate::labels::Label;
    use std::time::UNIX_EPOCH;

    const NOW: u64 = 1_800_000_000;

    fn visit(start: u64, secs: u64, url: &str, category: Category, topic: Option<&str>) -> Record {
        let place = Place { app_id: "com.brave.Browser".into(), app_name: "Brave".into(), title: None, url: Some(url.into()) };
        Record {
            episode: Episode {
                start: UNIX_EPOCH + Duration::from_secs(start),
                end: UNIX_EPOCH + Duration::from_secs(start + secs),
                kind: EpisodeKind::Active(place),
                continued: false,
                metrics: Metrics { attended: Duration::from_secs(secs), ..Metrics::default() },
            },
            label: Label { category, content_type: ContentType::Other, activity: None },
            topic: topic.map(String::from),
            intent: Some(Intent::Research),
            source: Source::Live,
        }
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(NOW)
    }

    #[test]
    fn confidence_rises_with_evidence_and_stays_below_one() {
        let values: Vec<f64> = [0.0, 1.0, 5.0, 50.0, 5000.0].iter().map(|&e| confidence(e)).collect();
        assert!(values.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(values.iter().all(|&c| (0.0..1.0).contains(&c)));
        assert_eq!(confidence(CONFIDENCE_K), 0.5);
    }

    #[test]
    fn category_shares_sum_to_one_including_unclassified() {
        let records = vec![
            visit(NOW - 600, 120, "https://x.com/home", Category::Social, None),
            visit(NOW - 400, 60, "https://unknown.example/", Category::Unclassified, None),
            visit(NOW - 300, 60, "https://github.com/a/b", Category::Work, None),
        ];
        let twin = Twin::build(&records, now(), View::Now);
        let total: f64 = twin.category_shares.iter().map(|(_, share)| share).sum();
        assert!((total - 1.0).abs() < 1e-9);
        assert!(twin.category_shares.iter().any(|(c, _)| *c == Category::Unclassified));
        assert_eq!(twin.category_shares[0].0, Category::Social);
    }

    #[test]
    fn a_twenty_second_return_to_the_same_site_is_a_check() {
        let records = vec![
            visit(NOW - 900, 120, "https://x.com/home", Category::Social, None),
            visit(NOW - 760, 200, "https://github.com/a/b", Category::Work, None),
            visit(NOW - 500, 20, "https://x.com/home", Category::Social, None),
        ];
        let twin = Twin::build(&records, now(), View::Now);
        assert_eq!(twin.checks.count, 1);
        assert_eq!(twin.checks.sites, [("x.com".to_string(), 1)]);
    }

    #[test]
    fn the_tree_goes_you_category_topic_site_and_hotter_with_more_evidence() {
        let mut records = vec![visit(NOW - 100, 60, "https://news.example/a", Category::News, Some("/News/Politics"))];
        for i in 0..20 {
            records.push(visit(NOW - 5000 + i * 100, 60, "https://doc.rust-lang.org/x", Category::Reference, Some("/A/Rust")));
        }
        let twin = Twin::build(&records, now(), View::LongTerm);
        let reference = twin.root.children.iter().find(|n| n.name == "Reference").unwrap();
        let news = twin.root.children.iter().find(|n| n.name == "News").unwrap();
        assert_eq!(reference.children[0].name, "Rust");
        assert_eq!(reference.children[0].children[0].name, "doc.rust-lang.org");
        assert!(reference.confidence() > news.confidence());
    }

    #[test]
    fn now_forgets_what_long_term_remembers() {
        let records = vec![visit(NOW - 60 * 86_400, 600, "https://old.example/", Category::Learning, None)];
        assert!(Twin::build(&records, now(), View::Now).root.children.is_empty());
        assert_eq!(Twin::build(&records, now(), View::LongTerm).root.children.len(), 1);
    }

    #[test]
    fn a_break_ends_a_focus_run() {
        let mut brk = visit(NOW - 400, 300, "https://x/", Category::Work, None);
        brk.episode.kind = EpisodeKind::Break;
        let records = vec![
            visit(NOW - 1000, 300, "https://github.com/a", Category::Work, None),
            visit(NOW - 700, 300, "https://github.com/b", Category::Work, None),
            brk,
            visit(NOW - 100, 60, "https://github.com/c", Category::Work, None),
        ];
        let focus = Twin::build(&records, now(), View::Now).focus;
        assert_eq!((focus.longest_run, focus.breaks), (600.0, 1));
    }
}
