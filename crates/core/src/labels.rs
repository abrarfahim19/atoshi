//! Labels for an Episode: Category, Content Type and Activity, from the
//! plain-text rules in `data/`. Terms: GLOSSARY.md.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use crate::episode::{EpisodeKind, Place};

macro_rules! label_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name { $($variant),* }

        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),*];

            pub fn name(self) -> &'static str {
                match self { $($name::$variant => stringify!($variant)),* }
            }
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(text: &str) -> Result<Self, String> {
                match text {
                    $(stringify!($variant) => Ok($name::$variant),)*
                    _ => Err(format!("unknown {} `{text}`", stringify!($name))),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.name())
            }
        }
    };
}

label_enum! {
    /// What a site or app is for.
    Category { Social, News, Entertainment, Learning, Reference, Work, Communication, Shopping, Search, AI, Private, Unclassified }
}

label_enum! {
    /// The form of a page.
    ContentType { Feed, Article, Video, Short, Thread, Search, Product, Docs, Code, Chat, Other }
}

label_enum! {
    /// What the user is observably doing.
    Activity { Coding, Writing, Reading, Watching, Scrolling, Messaging, Searching, Break }
}

label_enum! {
    /// Fine-grained task intent inferred across recent Episodes (GLOSSARY: Intent).
    Intent { Debugging, CodeReview, DocsLookup, DeepReading, Writing, Research, Shopping, FeedSkimming }
}

impl Intent {
    /// Criterion text used identically in SemIf prompts and Decision APIs.
    pub fn description(self) -> &'static str {
        match self {
            Intent::Debugging => "Debugging & Error Triage: investigating test/build failures, stack traces, errors, or fixes across terminal, docs, Q&A, or videos",
            Intent::CodeReview => "PR & Code Review: inspecting pull requests, diffs, commits, issues, or repository code changes",
            Intent::DocsLookup => "API & Docs Lookup: consulting reference documentation, SDK guides, or specs for implementation details",
            Intent::DeepReading => "Deep Reading & Study: sustained reading or watching of long-form articles, papers, essays, or educational talks",
            Intent::Writing => "Drafting & Authoring: actively writing prose, notes, docs, messages, or code with sustained typing",
            Intent::Research => "Topic & Thread Research: exploring search queries, discussion threads, forums, or multi-source comparisons",
            Intent::Shopping => "Comparative Shopping: evaluating product pages, pricing, reviews, or marketplaces",
            Intent::FeedSkimming => "Passive Feed Skimming: scrolling social feeds, short clips, or casual streams with brief attention",
        }
    }

    /// Fast Tier-0 fallback when no Decision Model backend is used.
    pub fn heuristic(label: Label, keys: u64, attended_secs: u64, max_scroll_pct: u8) -> Option<Self> {
        if label.activity == Some(Activity::Break) || label.category == Category::Private {
            return None;
        }
        Some(match (label.category, label.content_type) {
            (Category::Shopping, _) | (_, ContentType::Product) => Intent::Shopping,
            (_, ContentType::Feed | ContentType::Short) => Intent::FeedSkimming,
            (_, ContentType::Code) if keys < 25 => Intent::CodeReview,
            (_, ContentType::Docs) => Intent::DocsLookup,
            (_, ContentType::Search | ContentType::Thread) => Intent::Research,
            _ if keys >= 40 => Intent::Writing,
            (_, ContentType::Article | ContentType::Video) if attended_secs >= 90 || max_scroll_pct >= 50 => Intent::DeepReading,
            (Category::Social | Category::Entertainment, _) if attended_secs < 45 => Intent::FeedSkimming,
            (Category::Work, _) => Intent::Debugging,
            _ => Intent::Research,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label {
    pub category: Category,
    pub content_type: ContentType,
    pub activity: Option<Activity>,
}

struct UrlRule {
    content_type: ContentType,
    host: String,
    path: String,
}

/// OS lock-screen and system-chrome processes that are never user activity.
pub fn is_system_idle_app(app_id: &str, app_name: &str) -> bool {
    matches!(
        app_id,
        "com.apple.loginwindow"
            | "com.apple.ScreenSaver.Engine"
            | "com.apple.SecurityAgent"
            | "com.apple.UserNotificationCenter"
    ) || matches!(app_name, "loginwindow" | "ScreenSaverEngine" | "UserNotificationCenter")
}

/// The rules from `data/`: domains → Category, URL patterns → Content Type,
/// native apps → Category and Activity.
pub struct Labels {
    domains: HashMap<String, Category>,
    rules: Vec<UrlRule>,
    apps: HashMap<String, (Category, Option<Activity>)>,
    apps_lower: HashMap<String, (Category, Option<Activity>)>,
}

impl Labels {
    /// Parses `categories.tsv`, `url-rules.tsv` and `apps.tsv`. Lines starting with `#` are comments.
    pub fn parse(categories: &str, url_rules: &str, apps: &str) -> Result<Self, String> {
        let mut domains = HashMap::new();
        for (line, columns) in rows(categories) {
            let [domain, category] = columns[..] else { return Err(format!("categories.tsv:{line}: expected 2 columns")) };
            domains.insert(domain.to_ascii_lowercase(), parse_at("categories.tsv", line, category)?);
        }
        let mut rules = Vec::new();
        for (line, columns) in rows(url_rules) {
            let [content_type, host, path] = columns[..] else { return Err(format!("url-rules.tsv:{line}: expected 3 columns")) };
            let content_type = parse_at("url-rules.tsv", line, content_type)?;
            rules.push(UrlRule { content_type, host: host.to_ascii_lowercase(), path: path.to_string() });
        }
        let mut app_labels = HashMap::new();
        let mut apps_lower = HashMap::new();
        for (line, columns) in rows(apps) {
            let [app, category, activity @ ..] = &columns[..] else { return Err(format!("apps.tsv:{line}: expected 2 or 3 columns")) };
            let activity = match activity.first().filter(|a| !a.is_empty()) {
                Some(activity) => Some(parse_at("apps.tsv", line, activity)?),
                None => None,
            };
            let pair = (parse_at("apps.tsv", line, category)?, activity);
            app_labels.insert(app.to_string(), pair);
            apps_lower.insert(app.to_ascii_lowercase(), pair);
        }
        Ok(Self { domains, rules, apps: app_labels, apps_lower })
    }

    pub fn label(&self, kind: &EpisodeKind) -> Label {
        match kind {
            EpisodeKind::Break => {
                Label { category: Category::Unclassified, content_type: ContentType::Other, activity: Some(Activity::Break) }
            }
            EpisodeKind::Active(place) => self.label_place(place),
        }
    }

    fn label_place(&self, place: &Place) -> Label {
        if let Some(label) = place.url.as_deref().and_then(|url| self.label_url(url)) {
            return label;
        }
        let (category, activity) = self
            .apps
            .get(&place.app_id)
            .copied()
            .or_else(|| self.apps_lower.get(&place.app_id.to_ascii_lowercase()).copied())
            .or_else(|| self.apps_lower.get(&place.app_name.to_ascii_lowercase()).copied())
            .unwrap_or((Category::Unclassified, None));
        Label { category, content_type: ContentType::Other, activity }
    }

    /// Labels a web page; `None` if `url` has no host.
    pub fn label_url(&self, url: &str) -> Option<Label> {
        let (host, path) = split_url(url)?;
        let category = self.category(&host);
        let content_type = self
            .rules
            .iter()
            .find(|rule| glob(&rule.host, &host) && glob(&rule.path, &path))
            .map(|rule| rule.content_type)
            .unwrap_or(if category == Category::News && looks_like_article(&path) {
                ContentType::Article
            } else {
                ContentType::Other
            });
        Some(Label { category, content_type, activity: activity_for(category, content_type) })
    }

    /// The Category of a host; subdomains inherit their parent's.
    pub fn category(&self, host: &str) -> Category {
        let mut candidate = host;
        loop {
            if let Some(category) = self.domains.get(candidate) {
                return *category;
            }
            match candidate.split_once('.') {
                Some((_, parent)) if parent.contains('.') => candidate = parent,
                _ => return Category::Unclassified,
            }
        }
    }
}

fn activity_for(category: Category, content_type: ContentType) -> Option<Activity> {
    match content_type {
        ContentType::Feed | ContentType::Short => Some(Activity::Scrolling),
        ContentType::Video => Some(Activity::Watching),
        ContentType::Article | ContentType::Thread | ContentType::Docs => Some(Activity::Reading),
        ContentType::Search => Some(Activity::Searching),
        ContentType::Code => Some(Activity::Coding),
        ContentType::Chat => Some(Activity::Messaging),
        ContentType::Product | ContentType::Other => {
            (category == Category::Communication).then_some(Activity::Messaging)
        }
    }
}

/// Non-comment, non-empty lines split on tabs, with 1-based line numbers.
fn rows(text: &str) -> impl Iterator<Item = (usize, Vec<&str>)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|(index, line)| (index + 1, line.split('\t').map(str::trim).collect()))
}

fn parse_at<T: FromStr<Err = String>>(file: &str, line: usize, text: &str) -> Result<T, String> {
    text.parse().map_err(|error| format!("{file}:{line}: {error}"))
}

/// Splits a URL into its host (lowercase, without a leading `www.` or `m.`)
/// and its path with query.
fn split_url(url: &str) -> Option<(String, String)> {
    let rest = url.split_once("://")?.1;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, path) = match rest.find(['/', '?']) {
        Some(index) => rest.split_at(index),
        None => (rest, "/"),
    };
    let host = authority.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(&host).to_string();
    let path = if path.starts_with('?') { format!("/{path}") } else { path.to_string() };
    Some((host, path))
}

/// A year segment (`/2026/`) or a long hyphenated slug marks a news article.
fn looks_like_article(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    path.split('/').any(|segment| {
        let year = segment.len() == 4 && segment.bytes().all(|b| b.is_ascii_digit()) && segment.starts_with(['1', '2']);
        year || segment.matches('-').count() >= 3
    })
}

/// `*` matches any run of characters; everything else is literal.
fn glob(pattern: &str, text: &str) -> bool {
    let (pattern, text) = (pattern.as_bytes(), text.as_bytes());
    let (mut p, mut t) = (0, 0);
    let mut backtrack: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            backtrack = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((star, matched)) = backtrack {
            p = star + 1;
            t = matched + 1;
            backtrack = Some((star, matched + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&b| b == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> Labels {
        Labels::parse(
            include_str!("../../../data/categories.tsv"),
            include_str!("../../../data/url-rules.tsv"),
            include_str!("../../../data/apps.tsv"),
        )
        .expect("data/ files parse")
    }

    fn page(url: &str) -> (Category, ContentType, Option<Activity>) {
        let label = labels().label_url(url).expect("a label");
        (label.category, label.content_type, label.activity)
    }

    #[test]
    fn x_home_is_a_social_feed_you_scroll() {
        assert_eq!(page("https://x.com/home"), (Category::Social, ContentType::Feed, Some(Activity::Scrolling)));
    }

    #[test]
    fn a_youtube_video_is_watched() {
        assert_eq!(
            page("https://www.youtube.com/watch?v=abc"),
            (Category::Entertainment, ContentType::Video, Some(Activity::Watching))
        );
    }

    #[test]
    fn a_github_pull_request_is_coding() {
        assert_eq!(page("https://github.com/a/b/pull/1"), (Category::Work, ContentType::Code, Some(Activity::Coding)));
    }

    #[test]
    fn an_unknown_domain_is_unclassified() {
        assert_eq!(page("https://some-unknown-site.example/page"), (Category::Unclassified, ContentType::Other, None));
    }

    #[test]
    fn subdomains_inherit_and_news_slugs_are_articles() {
        assert_eq!(page("https://en.wikipedia.org/wiki/Rust"), (Category::Reference, ContentType::Docs, Some(Activity::Reading)));
        assert_eq!(
            page("https://www.theguardian.com/world/2026/nov/26/some-story"),
            (Category::News, ContentType::Article, Some(Activity::Reading))
        );
        assert_eq!(page("https://x.com/someone/status/123"), (Category::Social, ContentType::Thread, Some(Activity::Reading)));
    }

    #[test]
    fn query_only_search_urls_match() {
        assert_eq!(page("https://duckduckgo.com/?q=rust"), (Category::Search, ContentType::Search, Some(Activity::Searching)));
    }

    #[test]
    fn native_apps_get_their_category_and_activity() {
        let place = Place { app_id: "com.googlecode.iterm2".into(), app_name: "iTerm2".into(), title: None, url: None };
        let label = labels().label(&EpisodeKind::Active(place));
        assert_eq!((label.category, label.activity), (Category::Work, Some(Activity::Coding)));
    }

    #[test]
    fn glob_matches_stars_and_literals() {
        assert!(glob("google.*", "google.de"));
        assert!(glob("/*/*/pull/*", "/a/b/pull/1"));
        assert!(glob("/?*q=*", "/?q=rust"));
        assert!(!glob("/s?*", "/stores/x"));
        assert!(glob("*", ""));
        assert!(!glob("x.com", "ax.com"));
    }
}
