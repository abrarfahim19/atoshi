//! Presence Sensor: idle time, whether the display is kept awake, and input
//! counts. Read on one shared, coalesced tick; no event tap is installed.

use std::ptr::{self, NonNull};
use std::time::SystemTime;

use atoshi_core::{Signal, SignalKind};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString};
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
use objc2_io_kit::IOPMCopyAssertionsStatus;

const SESSION: CGEventSourceStateID = CGEventSourceStateID::CombinedSessionState;
const ANY_INPUT: CGEventType = CGEventType(u32::MAX);

#[derive(Clone, Copy)]
struct Counts {
    keys: u32,
    clicks: u32,
    scrolls: u32,
}

/// Remembers the previous reading so each sample reports what changed since.
#[derive(Default)]
pub struct Presence {
    counts: Option<Counts>,
    awake: Option<bool>,
}

impl Presence {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads presence now. Input is counted, never recorded: how many, not which.
    pub fn sample(&mut self) -> Vec<Signal> {
        let at = SystemTime::now();
        let mut signals = Vec::new();

        let awake = display_kept_awake();
        if self.awake.replace(awake) != Some(awake) {
            signals.push(Signal { at, kind: SignalKind::DisplayAwake { awake } });
        }

        let now = read_counts();
        if let Some(before) = self.counts.replace(now) {
            let delta = |after: u32, before: u32| u64::from(after.wrapping_sub(before));
            let (keys, clicks, scrolls) =
                (delta(now.keys, before.keys), delta(now.clicks, before.clicks), delta(now.scrolls, before.scrolls));
            if keys + clicks + scrolls > 0 {
                signals.push(Signal { at, kind: SignalKind::InputCounts { keys, clicks, scrolls } });
            }
        }

        let idle = CGEventSource::seconds_since_last_event_type(SESSION, ANY_INPUT);
        signals.push(Signal { at, kind: SignalKind::Idle { seconds: idle.max(0.0) as u64 } });
        signals
    }
}

fn read_counts() -> Counts {
    let count = |kind| CGEventSource::counter_for_event_type(SESSION, kind);
    Counts {
        keys: count(CGEventType::KeyDown),
        clicks: count(CGEventType::LeftMouseDown)
            .wrapping_add(count(CGEventType::RightMouseDown))
            .wrapping_add(count(CGEventType::OtherMouseDown)),
        scrolls: count(CGEventType::ScrollWheel),
    }
}

/// True while some app (a playing video, a call) prevents display sleep.
fn display_kept_awake() -> bool {
    let mut status: *const CFDictionary = ptr::null();
    if unsafe { IOPMCopyAssertionsStatus(&mut status) } != 0 {
        return false;
    }
    let Some(status) = NonNull::new(status.cast_mut()) else { return false };
    let status: CFRetained<CFDictionary> = unsafe { CFRetained::from_raw(status) };
    let status = unsafe { status.cast_unchecked::<CFString, CFNumber>() };
    let key = CFString::from_str("PreventUserIdleDisplaySleep");
    status.get(&key).and_then(|level| level.as_i64()).is_some_and(|level| level > 0)
}
