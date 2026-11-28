//! The menu bar: one calm place to see Atoshi is on, one switch to stop it,
//! and the way into the Twin.

use std::cell::RefCell;
use std::sync::atomic::Ordering;

use atoshi_core::sensor::Sensors;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
use objc2_foundation::NSString;

use crate::backends::{BackendMode, configured_mode, set_mode};
use crate::{Event, Events, PAUSED, dashboard};

struct Menu {
    sensors: Sensors,
    today: std::time::Duration,
    events: Events,
    item: Retained<NSStatusItem>,
    status: Retained<NSMenuItem>,
    pause: Retained<NSMenuItem>,
    backends: [(BackendMode, Retained<NSMenuItem>); 4],
    _target: Retained<Target>,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AtoshiMenuTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, _sender: Option<&AnyObject>) {
            toggle_pause();
        }

        #[unsafe(method(openTwin:))]
        fn open_twin(&self, _sender: Option<&AnyObject>) {
            dashboard::open();
        }

        #[unsafe(method(useBackendAuto:))]
        fn use_backend_auto(&self, _sender: Option<&AnyObject>) {
            choose_backend(BackendMode::Auto);
        }

        #[unsafe(method(useBackendDistil:))]
        fn use_backend_distil(&self, _sender: Option<&AnyObject>) {
            choose_backend(BackendMode::Distil);
        }

        #[unsafe(method(useBackendGemini:))]
        fn use_backend_gemini(&self, _sender: Option<&AnyObject>) {
            choose_backend(BackendMode::Gemini);
        }

        #[unsafe(method(useBackendEmbed:))]
        fn use_backend_embed(&self, _sender: Option<&AnyObject>) {
            choose_backend(BackendMode::Embed);
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            MENU.with_borrow(|menu| {
                if let Some(menu) = menu {
                    let _ = menu.events.send(Event::Stop);
                }
            });
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// Puts Atoshi in the menu bar. Call once, on the main thread.
pub fn install(mtm: MainThreadMarker, sensors: Sensors, events: Events) {
    let target = Target::new(mtm);
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let menu = NSMenu::new(mtm);
    let status = entry(mtm, "", None, "", &target);
    status.setEnabled(false);
    let pause = entry(mtm, "", Some(sel!(togglePause:)), "p", &target);
    menu.addItem(&status);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&pause);
    menu.addItem(&entry(mtm, "Open Twin", Some(sel!(openTwin:)), "t", &target));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let model_header = entry(mtm, "Decision Model", None, "", &target);
    model_header.setEnabled(false);
    menu.addItem(&model_header);
    let backends = [
        (BackendMode::Auto, entry(mtm, "", Some(sel!(useBackendAuto:)), "", &target)),
        (BackendMode::Distil, entry(mtm, "", Some(sel!(useBackendDistil:)), "", &target)),
        (BackendMode::Gemini, entry(mtm, "", Some(sel!(useBackendGemini:)), "", &target)),
        (BackendMode::Embed, entry(mtm, "", Some(sel!(useBackendEmbed:)), "", &target)),
    ];
    for (_, item) in &backends {
        menu.addItem(item);
    }
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&entry(mtm, "Quit Atoshi", Some(sel!(quit:)), "q", &target));
    item.setMenu(Some(&menu));
    MENU.with_borrow_mut(|slot| {
        *slot = Some(Menu {
            sensors,
            today: std::time::Duration::ZERO,
            events,
            item,
            status,
            pause,
            backends,
            _target: target,
        })
    });
    show_state(false);
}

fn entry(mtm: MainThreadMarker, title: &str, action: Option<Sel>, key: &str, target: &Target) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    };
    unsafe { item.setTarget(Some(target)) };
    item
}

fn toggle_pause() {
    let paused = MENU.with_borrow(|menu| menu.as_ref().map(|menu| menu.sensors.paused())).unwrap_or(false);
    set_paused(!paused);
}

/// Pause turns every Sensor off at its source and drops the Episode in
/// progress; Resume starts them again. Main thread only. Returns the new state.
pub fn set_paused(pause: bool) -> bool {
    let paused = MENU.with_borrow_mut(|menu| {
        let menu = menu.as_mut()?;
        if menu.sensors.paused() == pause {
            return Some(pause);
        }
        if !pause {
            PAUSED.store(false, Ordering::SeqCst);
            menu.sensors.resume();
            let _ = menu.events.send(Event::Resume);
        } else {
            PAUSED.store(true, Ordering::SeqCst);
            menu.sensors.pause();
            let _ = menu.events.send(Event::Pause);
        }
        Some(menu.sensors.paused())
    });
    if let Some(paused) = paused {
        show_state(paused);
    }
    paused.unwrap_or(pause)
}

/// Today's Attended Time, shown in the status line while learning.
pub fn set_today(attended: std::time::Duration) {
    let paused = MENU.with_borrow_mut(|menu| {
        let menu = menu.as_mut()?;
        menu.today = attended;
        Some(menu.sensors.paused())
    });
    if let Some(paused) = paused {
        show_state(paused);
    }
}

fn choose_backend(mode: BackendMode) {
    let _ = set_mode(mode);
    let paused = MENU.with_borrow(|menu| menu.as_ref().map(|menu| menu.sensors.paused())).unwrap_or(false);
    show_state(paused);
}

fn show_state(paused: bool) {
    MENU.with_borrow(|menu| {
        let Some(menu) = menu else { return };
        let mtm = MainThreadMarker::from(&*menu._target);
        let (icon, status, action) = if paused {
            ("○", "Paused: nothing is recorded".to_string(), "Resume Atoshi")
        } else {
            ("◉", format!("Learning · {} today", crate::show::short(menu.today)), "Pause Atoshi")
        };
        if let Some(button) = menu.item.button(mtm) {
            button.setTitle(&NSString::from_str(icon));
        }
        menu.status.setTitle(&NSString::from_str(&status));
        menu.pause.setTitle(&NSString::from_str(action));
        let active = configured_mode();
        for (mode, item) in &menu.backends {
            let mark = if *mode == active { "✓ " } else { "   " };
            item.setTitle(&NSString::from_str(&format!("{mark}{}", mode.label())));
        }
    });
}
