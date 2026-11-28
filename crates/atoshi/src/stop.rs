//! Ctrl-C and SIGTERM become an `Event::Stop`, so open Episodes are closed
//! before exit. The handler only writes one byte to a pipe; a thread blocked
//! on the pipe turns it into the event, which costs no wakeups while idle.

use std::sync::atomic::{AtomicI32, Ordering};

use crate::{Event, Events};

static WRITE_END: AtomicI32 = AtomicI32::new(-1);

extern "C" fn request_stop(_signal: libc::c_int) {
    let fd = WRITE_END.load(Ordering::Relaxed);
    if fd >= 0 {
        let byte = 1u8;
        unsafe { libc::write(fd, (&raw const byte).cast(), 1) };
    }
}

pub fn on_stop(events: Events) {
    let mut fds = [0 as libc::c_int; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return;
    }
    let [read_end, write_end] = fds;
    WRITE_END.store(write_end, Ordering::Relaxed);
    let handler = request_stop as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGTERM, handler);
    }
    std::thread::spawn(move || {
        let mut byte = 0u8;
        if unsafe { libc::read(read_end, (&raw mut byte).cast(), 1) } == 1 {
            let _ = events.send(Event::Stop);
        }
    });
}
