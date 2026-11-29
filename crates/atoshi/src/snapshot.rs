//! `atoshi snapshot <out.png>`: renders the dashboard in the same WebKit view
//! the app uses, offscreen, and saves it as a PNG. A developer tool: people
//! and AI coding tools can check the dashboard without opening it.

use std::cell::Cell;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapImageFileType, NSBitmapImageRep, NSImage,
    NSWindow, NSWindowStyleMask,
};
use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};
use objc2_foundation::{NSDictionary, NSError, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

use crate::view;

pub fn run(args: &[String]) -> ExitCode {
    let Some(out) = args.first().cloned() else {
        eprintln!("usage: atoshi snapshot <out.png>");
        return ExitCode::from(2);
    };
    let Some(mtm) = MainThreadMarker::new() else { return ExitCode::FAILURE };
    let html = match view::current_page() {
        Ok(raw) => raw.replacen(
            "<script>",
            "<style>.tree-svg.draw .node{opacity:1!important;animation:none!important}.tree-svg.draw .link{stroke-dashoffset:0!important;animation:none!important}.bar-fill,.kpi-meter i{transition:none!important}</style><script>window.requestAnimationFrame=(cb)=>{Promise.resolve().then(()=>cb(performance.now()));return 1;};",
            1,
        ),
        Err(error) => {
            eprintln!("atoshi snapshot: {error}");
            return ExitCode::FAILURE;
        }
    };
    NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    // Far off screen: WebKit lays out only inside a window.
    let frame = NSRect::new(NSPoint::new(-20_000.0, -20_000.0), NSSize::new(1240.0, 1180.0));
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
    let web = unsafe {
        WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), frame.size), &configuration)
    };
    window.setContentView(Some(&web));
    window.orderFrontRegardless();
    unsafe { web.loadHTMLString_baseURL(&NSString::from_str(&html), None) };
    spin(Duration::from_secs(2), || false);

    let done = Rc::new(Cell::new(false));
    let saved = Rc::new(Cell::new(false));
    let (done_in, saved_in, path) = (Rc::clone(&done), Rc::clone(&saved), out.clone());
    let handler = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
        if let Some(image) = unsafe { image.as_ref() } {
            saved_in.set(write_png(image, &path));
        }
        done_in.set(true);
    });
    unsafe { web.takeSnapshotWithConfiguration_completionHandler(None, &handler) };
    spin(Duration::from_secs(5), || done.get());
    window.orderOut(None);
    if saved.get() {
        println!("saved {out}");
        ExitCode::SUCCESS
    } else {
        eprintln!("atoshi snapshot: WebKit gave no image");
        ExitCode::FAILURE
    }
}

fn write_png(image: &NSImage, path: &str) -> bool {
    let Some(tiff) = image.TIFFRepresentation() else { return false };
    let Some(bitmap) = NSBitmapImageRep::imageRepWithData(&tiff) else { return false };
    let properties = NSDictionary::new();
    let Some(png) = (unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &properties) }) else {
        return false;
    };
    std::fs::write(path, png.to_vec()).is_ok()
}

/// Runs the main run loop until `until` holds or `limit` passes.
fn spin(limit: Duration, until: impl Fn() -> bool) {
    let started = Instant::now();
    while !until() && started.elapsed() < limit {
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.05, false);
    }
}
