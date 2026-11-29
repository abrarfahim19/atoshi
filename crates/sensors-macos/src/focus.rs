//! App focus (NSWorkspace) and window title (Accessibility) Sensor.
//! Push-driven: everything arrives as run-loop callbacks on the main thread.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::time::SystemTime;

use std::rc::Rc;

use atoshi_core::sensor::Sensor;
use atoshi_core::{Signal, SignalKind};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
};
use objc2_application_services::{AXError, AXIsProcessTrustedWithOptions, AXObserver, AXUIElement, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{
    CFDictionary, CFRetained, CFRunLoop, CFRunLoopSource, CFString, CFType, kCFBooleanTrue, kCFRunLoopDefaultMode,
};
use objc2_foundation::{NSNotification, NSObjectProtocol};

struct Watch {
    app: CFRetained<AXUIElement>,
    _observer: CFRetained<AXObserver>,
    source: CFRetained<CFRunLoopSource>,
}

struct State {
    send: Rc<dyn Fn(Signal)>,
    watch: Option<Watch>,
    last_title: Option<String>,
    _activation: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Whether Atoshi may read window titles. With `prompt`, macOS asks the user once.
pub fn accessibility_trusted(prompt: bool) -> bool {
    check_ax_trust(prompt)
}

fn check_ax_trust(prompt: bool) -> bool {
    if !prompt {
        // SAFETY: Passing `None` queries the current process's Accessibility trust without options.
        return unsafe { AXIsProcessTrustedWithOptions(None) };
    }
    // SAFETY: `kCFBooleanTrue` and `kAXTrustedCheckOptionPrompt` are immutable CoreFoundation/HIServices globals.
    let (Some(yes), key) = (unsafe { kCFBooleanTrue }, unsafe { kAXTrustedCheckOptionPrompt }) else {
        return false;
    };
    let options = CFDictionary::from_slices(&[key], &[yes]);
    // SAFETY: `options` is a valid CFDictionary containing `[kAXTrustedCheckOptionPrompt: kCFBooleanTrue]`.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) }
}

/// App focus and window titles, push-driven on the main thread's run loop.
/// Stopping it unregisters every observer: nothing is captured while stopped.
pub struct FocusSensor {
    send: Rc<dyn Fn(Signal)>,
}

impl FocusSensor {
    /// Must be created on the main thread; every Signal goes to `send`.
    pub fn new(send: impl Fn(Signal) + 'static) -> Self {
        Self { send: Rc::new(send) }
    }
}

impl Sensor for FocusSensor {
    fn name(&self) -> &'static str {
        "focus"
    }

    fn start(&mut self) {
        if self.running() {
            return;
        }
        STATE.with_borrow_mut(|state| {
            *state = Some(State { send: Rc::clone(&self.send), watch: None, last_title: None, _activation: None });
        });
        let workspace = NSWorkspace::sharedWorkspace();
        if let Some(app) = workspace.frontmostApplication() {
            activated(&app);
        }
        let on_activate = RcBlock::new(|notification: NonNull<NSNotification>| {
            if let Some(app) = running_app(unsafe { notification.as_ref() }) {
                activated(&app);
            }
        });
        let token = unsafe {
            workspace.notificationCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
                None,
                &on_activate,
            )
        };
        STATE.with_borrow_mut(|state| {
            if let Some(state) = state {
                state._activation = Some(token);
            }
        });
    }

    fn stop(&mut self) {
        let Some(state) = STATE.with_borrow_mut(Option::take) else { return };
        if let Some(token) = &state._activation {
            unsafe { NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(token.as_ref()) };
        }
        if let (Some(watch), Some(run_loop)) = (&state.watch, CFRunLoop::current()) {
            run_loop.remove_source(Some(&watch.source), unsafe { kCFRunLoopDefaultMode });
        }
    }

    fn running(&self) -> bool {
        STATE.with_borrow(Option::is_some)
    }
}

fn running_app(notification: &NSNotification) -> Option<Retained<NSRunningApplication>> {
    let info = notification.userInfo()?;
    let object = info.objectForKey(unsafe { NSWorkspaceApplicationKey })?;
    object.downcast::<NSRunningApplication>().ok()
}

fn activated(app: &NSRunningApplication) {
    let pid = app.processIdentifier();
    let Ok(pid_u32) = u32::try_from(pid) else { return };
    if pid <= 0 {
        return;
    }
    let app_id = app.bundleIdentifier().map(|id| id.to_string()).unwrap_or_else(|| format!("pid:{pid}"));
    let app_name = app.localizedName().map(|name| name.to_string()).unwrap_or_else(|| app_id.clone());
    if atoshi_core::labels::is_system_idle_app(&app_id, &app_name) {
        emit(SignalKind::DisplayAwake { awake: false });
        emit(SignalKind::Idle { seconds: 180 });
        return;
    }
    emit(SignalKind::AppFocus { app_id, app_name, pid: pid_u32 });
    watch(pid);
    title_changed();
}

fn emit(kind: SignalKind) {
    STATE.with_borrow(|state| {
        if let Some(state) = state {
            (state.send)(Signal { at: SystemTime::now(), kind });
        }
    });
}

/// Moves the Accessibility observer to the newly focused app.
fn watch(pid: i32) {
    let Some(run_loop) = CFRunLoop::current() else { return };
    let mode = unsafe { kCFRunLoopDefaultMode };
    STATE.with_borrow_mut(|state| {
        let Some(state) = state else { return };
        if let Some(old) = state.watch.take() {
            run_loop.remove_source(Some(&old.source), mode);
        }
        state.last_title = None;
        state.watch = new_watch(pid);
        if let Some(watch) = &state.watch {
            run_loop.add_source(Some(&watch.source), mode);
        }
    });
}

fn new_watch(pid: i32) -> Option<Watch> {
    if pid <= 0 {
        return None;
    }
    // SAFETY: `pid > 0` identifies a running macOS application; all returned CF pointers are checked for `AXError::Success` and non-null before `CFRetained::from_raw`.
    let app = unsafe { AXUIElement::new_application(pid) };
    let mut raw: *mut AXObserver = ptr::null_mut();
    let created = unsafe { AXObserver::create(pid, Some(on_ax_event), NonNull::from(&mut raw)) };
    if created != AXError::Success {
        return None;
    }
    let observer = unsafe { CFRetained::from_raw(NonNull::new(raw)?) };
    for name in ["AXFocusedWindowChanged", "AXTitleChanged"] {
        let name = CFString::from_str(name);
        unsafe { observer.add_notification(&app, &name, ptr::null_mut()) };
    }
    let source = unsafe { observer.run_loop_source() };
    Some(Watch { app, _observer: observer, source })
}

unsafe extern "C-unwind" fn on_ax_event(
    _observer: NonNull<AXObserver>,
    _element: NonNull<AXUIElement>,
    _notification: NonNull<CFString>,
    _refcon: *mut c_void,
) {
    title_changed();
}

fn title_changed() {
    let title = STATE.with_borrow(|state| state.as_ref()?.watch.as_ref().and_then(|watch| focused_title(&watch.app)));
    let Some(title) = title else { return };
    let changed = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        if state.last_title.as_ref() == Some(&title) {
            return None;
        }
        state.last_title = Some(title.clone());
        Some(())
    });
    if changed.is_some() {
        emit(SignalKind::WindowTitle { title });
    }
}

fn focused_title(app: &AXUIElement) -> Option<String> {
    let window = copy_attribute(app, "AXFocusedWindow")?.downcast::<AXUIElement>().ok()?;
    let title = copy_attribute(&window, "AXTitle")?.downcast::<CFString>().ok()?.to_string();
    (!title.is_empty()).then_some(title)
}

fn copy_attribute(element: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let name = CFString::from_str(name);
    let mut value: *const CFType = ptr::null();
    let copied = unsafe { element.copy_attribute_value(&name, NonNull::from(&mut value)) };
    if copied != AXError::Success {
        return None;
    }
    NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) })
}
