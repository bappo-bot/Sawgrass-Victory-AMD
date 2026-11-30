//! `VICTORY_UI_PROBE=1` (off without it; `victory-loader`'s `resolution` has
//! the other half): what the title presents (how many planes, the shape of
//! each one's first resource), said when it changes, and each shape of
//! render target it makes, said once. Nothing is changed.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_UI_PROBE").is_ok_and(|v| v.trim() == "1"))
}

/// Width, height and format of a plane's first resource.
type Shape = Option<(u64, u32, u32)>;

/// A present of `planes` planes.
pub(crate) fn presented(frame: u64, planes: u32, first: Shape, second: Shape) {
    static LAST: Mutex<Option<(u32, Shape, Shape)>> = Mutex::new(None);
    let now = Some((planes, first, second));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last != now {
        *last = now;
        tracing::info!(
            frame,
            planes,
            first = ?first,
            second = ?second,
            "ui probe: the planes of the title's present and their first resources (width, height, format); said when they change"
        );
    }
}

/// A texture the title made, with its description's flags (1: a render
/// target).
pub(crate) fn made(width: u64, height: u32, format: u32, flags: u32) {
    if flags & 1 == 0 || !on() {
        return;
    }
    static SEEN: Mutex<Option<HashSet<(u64, u32, u32)>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.get_or_insert_with(HashSet::new).insert((width, height, format)) {
        tracing::info!(width, height, format, flags, "ui probe: the title made a render target of this shape (each shape once)");
    }
}
