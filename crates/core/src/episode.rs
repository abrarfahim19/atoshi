//! Turns a stream of Signals into Episodes. Terms: GLOSSARY.md (Episode,
//! Metric, Attended Time). Signals are consumed here and never kept.

use std::ops::AddAssign;
use std::time::{Duration, SystemTime};

use crate::signal::{Signal, SignalKind};

/// Where the user is: one app, and within it one window or one page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub app_id: String,
    pub app_name: String,
    pub title: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpisodeKind {
    Active(Place),
    Break,
}

/// Metrics measured over one Episode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Metrics {
    pub attended: Duration,
    pub keys: u64,
    pub clicks: u64,
    pub scrolls: u64,
    pub words: u32,
    pub max_scroll_pct: u8,
}

impl AddAssign for Metrics {
    fn add_assign(&mut self, other: Self) {
        self.attended = self.attended.saturating_add(other.attended);
        self.keys = self.keys.saturating_add(other.keys);
        self.clicks = self.clicks.saturating_add(other.clicks);
        self.scrolls = self.scrolls.saturating_add(other.scrolls);
        self.words = self.words.max(other.words);
        self.max_scroll_pct = self.max_scroll_pct.max(other.max_scroll_pct);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    pub start: SystemTime,
    pub end: SystemTime,
    pub kind: EpisodeKind,
    /// Set when this Episode continues the previous one after a long stretch was split.
    pub continued: bool,
    pub metrics: Metrics,
}

impl Episode {
    pub fn duration(&self) -> Duration {
        elapsed(self.start, self.end)
    }
}

/// The lean rules v0 (plan.md).
#[derive(Debug, Clone)]
pub struct Rules {
    /// No input for this long, with nothing keeping the display awake, is a Break.
    pub break_after: Duration,
    /// Longer stretches in one place are split into linked Episodes.
    pub split_after: Duration,
    /// Shorter Episodes join the Episode before them.
    pub merge_under: Duration,
    /// Time counts as attended while the last input is at most this old.
    pub attend_window: Duration,
    /// Apps whose place is the active tab reported by the browser extension.
    pub browsers: Vec<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            break_after: Duration::from_secs(180),
            split_after: Duration::from_secs(300),
            merge_under: Duration::from_secs(5),
            attend_window: Duration::from_secs(60),
            browsers: [
                "com.brave.Browser",
                "com.brave.Browser.nightly",
                "com.google.Chrome",
                "org.mozilla.firefox",
                "brave-browser",
                "google-chrome",
                "firefox",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

struct Open {
    start: SystemTime,
    kind: EpisodeKind,
    continued: bool,
    metrics: Metrics,
    accrued_to: SystemTime,
}

/// Feeds on Signals and hands back closed Episodes.
#[derive(Default)]
pub struct EpisodeBuilder {
    rules: Rules,
    open: Option<Open>,
    /// The last closed Episode, held back so a following flick can join it.
    held: Option<Episode>,
    app: Option<(String, String)>,
    title: Option<String>,
    page: Option<(String, String)>,
    awake: bool,
    last_input: Option<SystemTime>,
}

impl EpisodeBuilder {
    pub fn new(rules: Rules) -> Self {
        Self { rules, ..Self::default() }
    }

    /// Feeds one Signal and returns the Episodes it closed.
    pub fn push(&mut self, signal: Signal) -> Vec<Episode> {
        let mut out = Vec::new();
        let t = signal.at;
        // A Break starts at the last input, so split only up to then.
        let split_until = match signal.kind {
            SignalKind::Idle { seconds } if Duration::from_secs(seconds) >= self.rules.break_after && !self.awake => {
                t.checked_sub(Duration::from_secs(seconds)).unwrap_or(t)
            }
            _ => t,
        };
        self.split_long(split_until, &mut out);
        match signal.kind {
            SignalKind::AppFocus { app_id, app_name, .. } => {
                if self.app.as_ref().map(|(id, _)| id) != Some(&app_id) {
                    self.title = None;
                }
                self.app = Some((app_id, app_name));
                self.move_to_current_place(t, &mut out);
            }
            SignalKind::WindowTitle { title } => {
                if !self.in_browser() {
                    self.title = Some(clean_title(&title));
                    self.move_to_current_place(t, &mut out);
                }
            }
            SignalKind::Page { url, title, transition } => {
                let is_reload = transition.as_deref() == Some("reload");
                let same_url = self.page.as_ref().is_some_and(|(known, _)| *known == url);
                self.page = Some((url, title));
                if same_url || is_reload {
                    self.retitle_open_page();
                } else {
                    self.move_to_current_place(t, &mut out);
                }
            }
            SignalKind::PageSummary { url, words, max_scroll_pct, video_playing, .. } => {
                if video_playing {
                    let prev_awake = self.awake;
                    self.awake = true;
                    self.accrue(t);
                    self.awake = prev_awake;
                }
                if let Some(Open { kind: EpisodeKind::Active(place), metrics, .. }) = &mut self.open
                    && place.url.as_deref() == Some(url.as_str())
                {
                    metrics.words = metrics.words.max(words);
                    metrics.max_scroll_pct = metrics.max_scroll_pct.max(max_scroll_pct);
                } else if let Some(Episode { kind: EpisodeKind::Active(place), metrics, .. }) = &mut self.held
                    && place.url.as_deref() == Some(url.as_str())
                {
                    metrics.words = metrics.words.max(words);
                    metrics.max_scroll_pct = metrics.max_scroll_pct.max(max_scroll_pct);
                }
            }
            SignalKind::InputCounts { keys, clicks, scrolls } => {
                if let Some(open) = &mut self.open {
                    open.metrics += Metrics { keys, clicks, scrolls, ..Metrics::default() };
                }
            }
            SignalKind::Idle { seconds } => {
                let idle = Duration::from_secs(seconds);
                let last_input = t.checked_sub(idle).unwrap_or(t);
                self.last_input = Some(last_input);
                self.observe_idle(t, last_input, idle, &mut out);
            }
            SignalKind::DisplayAwake { awake } => {
                self.accrue(t);
                self.awake = awake;
            }
        }
        out
    }

    /// Releases the held Episode once the open one is too long to be a flick.
    /// Call it every few seconds so closed Episodes do not wait for the next Signal.
    pub fn tick(&mut self, t: SystemTime) -> Vec<Episode> {
        let mut out = Vec::new();
        self.split_long(t, &mut out);
        let settled = self.open.as_ref().is_none_or(|open| elapsed(open.start, t) >= self.rules.merge_under);
        if settled {
            out.extend(self.held.take());
        }
        out
    }

    /// Pause: drops the Episode in progress (the user may have opened the
    /// private thing before pausing) and forgets where the user was. Returns
    /// the Episodes that had already closed.
    pub fn pause(&mut self) -> Vec<Episode> {
        self.open = None;
        self.app = None;
        self.title = None;
        self.page = None;
        self.last_input = None;
        self.held.take().into_iter().collect()
    }

    /// Closes everything at `t`, e.g. on quit.
    pub fn flush(&mut self, t: SystemTime) -> Vec<Episode> {
        let mut out = Vec::new();
        self.split_long(t, &mut out);
        self.close(t, &mut out);
        out.extend(self.held.take());
        out
    }

    fn in_browser(&self) -> bool {
        self.app.as_ref().is_some_and(|(id, _)| self.rules.browsers.contains(id))
    }

    fn current_place(&self) -> Option<Place> {
        let (app_id, app_name) = self.app.clone()?;
        let (title, url) = match (self.in_browser(), &self.page) {
            (true, Some((url, title))) => (Some(title.clone()), Some(url.clone())),
            (true, None) => (None, None),
            (false, _) => (self.title.clone(), None),
        };
        Some(Place { app_id, app_name, title, url })
    }

    fn move_to_current_place(&mut self, t: SystemTime, out: &mut Vec<Episode>) {
        let Some(place) = self.current_place() else { return };
        match &mut self.open {
            // A Break lasts until input resumes; the new place is picked up then.
            Some(Open { kind: EpisodeKind::Break, .. }) => {}
            Some(Open { kind: EpisodeKind::Active(current), .. }) if *current == place => {}
            // The title or page arrived just after the app: fill it in.
            Some(Open { kind: EpisodeKind::Active(current), .. })
                if current.app_id == place.app_id && current.title.is_none() && current.url.is_none() =>
            {
                *current = place;
            }
            _ => {
                self.close(t, out);
                self.open_at(t, EpisodeKind::Active(place), false);
            }
        }
    }

    /// Same page, new title (a single-page app updated it): keep the latest title.
    fn retitle_open_page(&mut self) {
        let Some((url, title)) = &self.page else { return };
        if let Some(Open { kind: EpisodeKind::Active(place), .. }) = &mut self.open
            && place.url.as_ref() == Some(url)
        {
            place.title = Some(title.clone());
        }
    }

    fn observe_idle(&mut self, t: SystemTime, last_input: SystemTime, idle: Duration, out: &mut Vec<Episode>) {
        let on_break = matches!(self.open, Some(Open { kind: EpisodeKind::Break, .. }));
        if on_break {
            if idle < self.rules.break_after {
                self.close(last_input, out);
                if let Some(place) = self.current_place() {
                    self.open_at(last_input, EpisodeKind::Active(place), false);
                }
                self.accrue(t);
            }
        } else if idle >= self.rules.break_after && !self.awake {
            // Never date a Break before the Episode it ends: Atoshi may only
            // just have started or resumed.
            let start = self.open.as_ref().map_or(last_input, |open| open.start.max(last_input));
            self.close(start, out);
            self.open_at(start, EpisodeKind::Break, false);
        } else {
            self.accrue(t);
        }
    }

    fn split_long(&mut self, t: SystemTime, out: &mut Vec<Episode>) {
        if self.rules.split_after.is_zero() {
            return;
        }
        loop {
            let Some(Open { start, kind: EpisodeKind::Active(place), .. }) = &self.open else { return };
            let Some(cut) = start.checked_add(self.rules.split_after) else { return };
            if cut > t {
                return;
            }
            let place = place.clone();
            self.close(cut, out);
            self.open_at(cut, EpisodeKind::Active(place), true);
        }
    }

    fn open_at(&mut self, t: SystemTime, kind: EpisodeKind, continued: bool) {
        self.open = Some(Open { start: t, kind, continued, metrics: Metrics::default(), accrued_to: t });
    }

    fn accrue(&mut self, t: SystemTime) {
        let Some(open) = &mut self.open else { return };
        if t <= open.accrued_to {
            return;
        }
        if let EpisodeKind::Active(_) = open.kind {
            let attended_until = match self.last_input {
                Some(input) if !self.awake => {
                    input.checked_add(self.rules.attend_window).unwrap_or(t).clamp(open.accrued_to, t)
                }
                _ => t,
            };
            open.metrics.attended = open.metrics.attended.saturating_add(elapsed(open.accrued_to, attended_until));
        }
        open.accrued_to = t;
    }

    fn close(&mut self, t: SystemTime, out: &mut Vec<Episode>) {
        self.accrue(t);
        let Some(open) = self.open.take() else { return };
        let end = t.max(open.start);
        if end == open.start && matches!(open.kind, EpisodeKind::Active(_)) {
            // An Episode with no time in it has nothing to keep.
            return;
        }
        let mut metrics = open.metrics;
        metrics.attended = metrics.attended.min(elapsed(open.start, end));
        let episode = Episode { start: open.start, end, kind: open.kind, continued: open.continued, metrics };
        self.emit(episode, out);
    }

    fn emit(&mut self, episode: Episode, out: &mut Vec<Episode>) {
        let flick = matches!(episode.kind, EpisodeKind::Active(_)) && episode.duration() < self.rules.merge_under;
        match self.held.take() {
            Some(mut previous) if flick && matches!(previous.kind, EpisodeKind::Active(_)) => {
                previous.end = episode.end;
                previous.metrics += episode.metrics;
                self.held = Some(previous);
            }
            Some(previous) => {
                out.push(previous);
                self.held = Some(episode);
            }
            None => self.held = Some(episode),
        }
    }
}

/// Drops leading status glyphs (spinners like ◐ ✳ ⠋, unread dots) so an
/// animated title stays one place.
fn clean_title(title: &str) -> String {
    title.trim_start_matches(|c: char| !c.is_alphanumeric() && !"([{\"'".contains(c)).trim_end().to_string()
}

fn elapsed(from: SystemTime, to: SystemTime) -> Duration {
    to.duration_since(from).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn signal(secs: u64, kind: SignalKind) -> Signal {
        Signal { at: at(secs), kind }
    }

    fn focus(secs: u64, app: &str) -> Signal {
        signal(secs, SignalKind::AppFocus { app_id: app.into(), app_name: app.into(), pid: 1 })
    }

    fn idle(secs: u64, idle: u64) -> Signal {
        signal(secs, SignalKind::Idle { seconds: idle })
    }

    fn page(secs: u64, url: &str, title: &str) -> Signal {
        signal(secs, SignalKind::Page { url: url.into(), title: title.into(), transition: None })
    }

    fn run(signals: Vec<Signal>, flush_at: u64) -> Vec<Episode> {
        let mut builder = EpisodeBuilder::new(Rules::default());
        let mut episodes: Vec<Episode> = signals.into_iter().flat_map(|s| builder.push(s)).collect();
        episodes.extend(builder.flush(at(flush_at)));
        episodes
    }

    fn app_of(episode: &Episode) -> &str {
        match &episode.kind {
            EpisodeKind::Active(place) => &place.app_id,
            EpisodeKind::Break => "BREAK",
        }
    }

    fn span(episode: &Episode) -> (u64, u64) {
        let secs = |t: SystemTime| t.duration_since(UNIX_EPOCH).unwrap().as_secs();
        (secs(episode.start), secs(episode.end))
    }

    #[test]
    fn focus_change_opens_a_new_episode() {
        let episodes = run(vec![focus(0, "A"), focus(60, "B")], 120);
        assert_eq!(episodes.iter().map(app_of).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!(span(&episodes[0]), (0, 60));
        assert_eq!(span(&episodes[1]), (60, 120));
    }

    #[test]
    fn three_minutes_without_input_is_a_break() {
        let episodes = run(vec![focus(0, "A"), idle(100, 5), idle(300, 200)], 400);
        assert_eq!(episodes.iter().map(app_of).collect::<Vec<_>>(), ["A", "BREAK"]);
        assert_eq!(span(&episodes[0]), (0, 100));
        assert_eq!(span(&episodes[1]), (100, 400));
    }

    #[test]
    fn input_after_a_break_opens_a_new_episode() {
        let episodes = run(vec![focus(0, "A"), idle(300, 250), idle(400, 2)], 450);
        assert_eq!(episodes.iter().map(app_of).collect::<Vec<_>>(), ["A", "BREAK", "A"]);
        assert_eq!(span(&episodes[1]), (50, 398));
        assert_eq!(span(&episodes[2]), (398, 450));
    }

    #[test]
    fn no_break_while_the_display_is_kept_awake() {
        let awake = signal(10, SignalKind::DisplayAwake { awake: true });
        let episodes = run(vec![focus(0, "A"), awake, idle(250, 240)], 260);
        assert_eq!(episodes.iter().map(app_of).collect::<Vec<_>>(), ["A"]);
        assert_eq!(episodes[0].metrics.attended, Duration::from_secs(260));
    }

    #[test]
    fn twelve_minutes_in_one_place_become_three_linked_episodes() {
        let episodes = run(vec![focus(0, "A")], 720);
        assert_eq!(episodes.iter().map(span).collect::<Vec<_>>(), [(0, 300), (300, 600), (600, 720)]);
        assert_eq!(episodes.iter().map(|e| e.continued).collect::<Vec<_>>(), [false, true, true]);
    }

    #[test]
    fn a_three_second_flick_joins_the_episode_before_it() {
        let episodes = run(vec![focus(0, "A"), focus(60, "B"), focus(63, "A")], 120);
        assert_eq!(episodes.iter().map(app_of).collect::<Vec<_>>(), ["A", "A"]);
        assert_eq!(span(&episodes[0]), (0, 63));
    }

    #[test]
    fn attended_time_excludes_idle_beyond_the_window() {
        let episodes = run(vec![focus(0, "A"), idle(10, 0), idle(150, 140)], 150);
        assert_eq!(episodes[0].metrics.attended, Duration::from_secs(70));
        assert_eq!(episodes[0].duration(), Duration::from_secs(150));
    }

    #[test]
    fn tick_releases_a_closed_episode_once_the_next_one_cannot_be_a_flick() {
        let mut builder = EpisodeBuilder::new(Rules::default());
        builder.push(focus(0, "A"));
        assert!(builder.push(focus(60, "B")).is_empty(), "A is held in case B is a flick");
        assert!(builder.tick(at(62)).is_empty(), "B is only 2 s old");
        let released = builder.tick(at(66));
        assert_eq!(released.iter().map(app_of).collect::<Vec<_>>(), ["A"]);
    }

    #[test]
    fn a_break_found_right_after_starting_begins_no_earlier_than_the_episode() {
        // Started (or resumed) at 500 while the user had been away since 100.
        let episodes = run(vec![focus(500, "A"), idle(505, 405)], 600);
        assert_eq!(episodes.iter().map(app_of).collect::<Vec<_>>(), ["BREAK"]);
        assert_eq!(span(&episodes[0]), (500, 600));
    }

    #[test]
    fn pause_drops_the_episode_in_progress() {
        let mut builder = EpisodeBuilder::new(Rules::default());
        builder.push(focus(0, "A"));
        builder.push(focus(60, "Private app"));
        let kept = builder.pause();
        assert_eq!(kept.iter().map(app_of).collect::<Vec<_>>(), ["A"]);
        assert!(builder.flush(at(120)).is_empty(), "nothing of the private app remains");
    }

    #[test]
    fn input_counts_add_to_the_open_episode() {
        let counts = signal(5, SignalKind::InputCounts { keys: 12, clicks: 3, scrolls: 40 });
        let episodes = run(vec![focus(0, "A"), counts], 60);
        let m = episodes[0].metrics;
        assert_eq!((m.keys, m.clicks, m.scrolls), (12, 3, 40));
    }

    #[test]
    fn window_title_changes_open_episodes_outside_browsers() {
        let title = |secs, t: &str| signal(secs, SignalKind::WindowTitle { title: t.into() });
        let episodes = run(vec![focus(0, "A"), title(0, "one"), title(30, "two")], 60);
        let titles: Vec<_> = episodes
            .iter()
            .map(|e| match &e.kind {
                EpisodeKind::Active(p) => p.title.clone(),
                EpisodeKind::Break => None,
            })
            .collect();
        assert_eq!(titles, [Some("one".to_string()), Some("two".to_string())]);
    }

    #[test]
    fn an_animated_spinner_in_a_title_stays_one_place() {
        let title = |secs, t: &str| signal(secs, SignalKind::WindowTitle { title: t.into() });
        let episodes = run(
            vec![focus(0, "iTerm2"), title(0, "◐ grill with docs"), title(1, "◓ grill with docs"), title(2, "✳ grill with docs")],
            60,
        );
        assert_eq!(episodes.len(), 1);
        match &episodes[0].kind {
            EpisodeKind::Active(place) => assert_eq!(place.title.as_deref(), Some("grill with docs")),
            EpisodeKind::Break => panic!("expected an active Episode"),
        }
    }

    #[test]
    fn in_a_browser_the_page_is_the_place_and_title_only_changes_do_not_split() {
        let episodes = run(
            vec![
                focus(0, "com.brave.Browser"),
                page(0, "https://x.com/home", "Home / X"),
                page(30, "https://x.com/home", "(1) Home / X"),
                page(40, "https://example.com/a", "Article"),
            ],
            90,
        );
        let pages: Vec<_> = episodes
            .iter()
            .map(|e| match &e.kind {
                EpisodeKind::Active(p) => (p.url.clone().unwrap_or_default(), p.title.clone().unwrap_or_default()),
                EpisodeKind::Break => Default::default(),
            })
            .collect();
        assert_eq!(
            pages,
            [
                ("https://x.com/home".to_string(), "(1) Home / X".to_string()),
                ("https://example.com/a".to_string(), "Article".to_string())
            ]
        );
    }

    #[test]
    fn a_page_seen_in_the_background_becomes_the_place_when_the_browser_is_focused() {
        let episodes = run(
            vec![focus(0, "Finder"), page(10, "https://news.example/story", "Story"), focus(20, "com.brave.Browser")],
            60,
        );
        assert_eq!(episodes.iter().map(app_of).collect::<Vec<_>>(), ["Finder", "com.brave.Browser"]);
        match &episodes[1].kind {
            EpisodeKind::Active(p) => assert_eq!(p.url.as_deref(), Some("https://news.example/story")),
            EpisodeKind::Break => panic!("expected an active Episode"),
        }
    }

    #[test]
    fn page_summary_attaches_words_and_scroll_depth_even_just_after_tab_switch() {
        let summary = signal(
            40,
            SignalKind::PageSummary {
                url: "https://docs.rs/tokio".into(),
                og_type: Some("article".into()),
                ld_type: None,
                words: 1420,
                max_scroll_pct: 78,
                video_playing: false,
            },
        );
        let episodes = run(
            vec![
                focus(0, "com.brave.Browser"),
                page(0, "https://docs.rs/tokio", "tokio - Rust"),
                page(40, "https://github.com/tokio-rs/tokio", "tokio repo"),
                summary,
            ],
            100,
        );
        assert_eq!(episodes.len(), 2);
        assert_eq!((episodes[0].metrics.words, episodes[0].metrics.max_scroll_pct), (1420, 78));
    }

    #[test]
    fn extreme_input_counts_saturate_without_overflow() {
        let huge = signal(5, SignalKind::InputCounts { keys: u64::MAX - 2, clicks: u64::MAX, scrolls: 10 });
        let more = signal(10, SignalKind::InputCounts { keys: 100, clicks: 50, scrolls: u64::MAX });
        let episodes = run(vec![focus(0, "A"), huge, more], 60);
        let m = episodes[0].metrics;
        assert_eq!((m.keys, m.clicks, m.scrolls), (u64::MAX, u64::MAX, u64::MAX));
    }
}
