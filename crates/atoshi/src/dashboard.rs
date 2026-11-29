//! The dashboard window: the system web view showing the Tree, the X Mirror
//! and the Ledger. Opened from the menu bar; reopening refreshes it.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSBackingStoreType, NSMenu, NSMenuItem, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

use crate::{ui_api, view};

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
    let html = match view::current_page() {
        Ok(html) => html,
        Err(error) => {
            eprintln!("atoshi: cannot open the dashboard: {error}");
            return;
        }
    };
    let base_url = ui_api::endpoint().and_then(|ep| NSURL::URLWithString(&NSString::from_str(&format!("{}/", ep.url))));
    DASHBOARD.with_borrow_mut(|slot| {
        let dashboard = slot.get_or_insert_with(|| create(mtm));
        unsafe { dashboard.web.loadHTMLString_baseURL(&NSString::from_str(&html), base_url.as_deref()) };
        dashboard.window.makeKeyAndOrderFront(None);
    });
    NSApplication::sharedApplication(mtm).activate();
}

fn create(mtm: MainThreadMarker) -> Dashboard {
    install_edit_menu(mtm);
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

/// Installs an invisible AppKit `mainMenu` with standard Edit & Window key equivalents
/// so `Cmd+V`, `Cmd+C`, `Cmd+X`, `Cmd+A`, `Cmd+Z`, `Cmd+Shift+Z`, and `Cmd+W` route
/// through the responder chain into `WKWebView` inputs in this accessory menu-bar app.
fn install_edit_menu(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    if app.mainMenu().is_some() {
        return;
    }
    let main_menu = NSMenu::new(mtm);

    // Application menu placeholder (required first item in macOS mainMenu).
    let app_item = NSMenuItem::new(mtm);
    let app_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Atoshi"));
    app_item.setSubmenu(Some(&app_menu));
    main_menu.addItem(&app_item);

    // Edit menu: nil target routes to the focused WKWebView first responder.
    let edit_item = NSMenuItem::new(mtm);
    let edit_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Edit"));
    let add_item = |menu: &NSMenu, title: &str, action: objc2::runtime::Sel, key: &str| {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        menu.addItem(&item);
    };
    add_item(&edit_menu, "Undo", sel!(undo:), "z");
    add_item(&edit_menu, "Redo", sel!(redo:), "Z");
    edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_item(&edit_menu, "Cut", sel!(cut:), "x");
    add_item(&edit_menu, "Copy", sel!(copy:), "c");
    add_item(&edit_menu, "Paste", sel!(paste:), "v");
    add_item(&edit_menu, "Select All", sel!(selectAll:), "a");
    edit_item.setSubmenu(Some(&edit_menu));
    main_menu.addItem(&edit_item);

    // Window menu: Cmd+W closes the dashboard cleanly.
    let win_item = NSMenuItem::new(mtm);
    let win_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Window"));
    add_item(&win_menu, "Close Window", sel!(performClose:), "w");
    win_item.setSubmenu(Some(&win_menu));
    main_menu.addItem(&win_item);

    app.setMainMenu(Some(&main_menu));
}
