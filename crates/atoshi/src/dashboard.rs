//! The dashboard window: the system web view showing the Tree, the X Mirror
//! and the Ledger. Opened from the menu bar; reopening refreshes it.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSBackingStoreType, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

use crate::view;

struct Dashboard {
    window: Retained<NSWindow>,
    web: Retained<WKWebView>,
}

thread_local! {
    static DASHBOARD: RefCell<Option<Dashboard>> = const { RefCell::new(None) };
}

/// Opens (or refreshes and raises) the dashboard. Main thread only.
pub fn open() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let oracle = crate::oracle::ensure_background_server();
    let oracle_refs = oracle.as_ref().map(|(u, t)| (u.as_str(), t.as_str()));
    let html = match view::current_page_with_oracle(oracle_refs) {
        Ok(html) => html,
        Err(error) => {
            eprintln!("atoshi: cannot open the dashboard: {error}");
            return;
        }
    };
    DASHBOARD.with_borrow_mut(|slot| {
        let dashboard = slot.get_or_insert_with(|| create(mtm));
        unsafe { dashboard.web.loadHTMLString_baseURL(&NSString::from_str(&html), None) };
        dashboard.window.makeKeyAndOrderFront(None);
    });
    NSApplication::sharedApplication(mtm).activate();
}

fn create(mtm: MainThreadMarker) -> Dashboard {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1120.0, 820.0));
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str("Atoshi"));
    window.center();
    let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
    let web = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &configuration) };
    window.setContentView(Some(&web));
    Dashboard { window, web }
}
