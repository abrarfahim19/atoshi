//! The Signal: the one OS-neutral contract between Sensors and the core.

use std::time::SystemTime;

/// One raw observation from a Sensor. Signals live in memory only and are
/// discarded once their Episode closes; they never reach the store.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub at: SystemTime,
    pub kind: SignalKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SignalKind {
    /// The frontmost app changed.
    AppFocus { app_id: String, app_name: String, pid: u32 },
    /// The focused window's title changed.
    WindowTitle { title: String },
    /// The active browser tab changed or navigated.
    Page { url: String, title: String, transition: Option<String> },
    /// Summary measured when leaving or hiding a browser page (no page text).
    PageSummary {
        url: String,
        og_type: Option<String>,
        ld_type: Option<String>,
        words: u32,
        max_scroll_pct: u8,
        video_playing: bool,
    },
    /// Input counts since the previous reading: how many, never which.
    InputCounts { keys: u64, clicks: u64, scrolls: u64 },
    /// Seconds since the user's last input.
    Idle { seconds: u64 },
    /// Whether something (a video, a call) is keeping the display awake.
    DisplayAwake { awake: bool },
}
