//! Raw twins of buffer views that begin between two multiples of 16 bytes,
//! on a card whose descriptors cannot be moved there (`VICTORY_RAW_SKEW=1`;
//! off by default).
//!
//! A raw view begins on 16 bytes; the title's views begin on any dword. The
//! raw twin of such a view is made from the 16 bytes below and moved on in
//! its descriptor (`crate::descriptor::host::move_raw`), which works where
//! the descriptor is the view's address and size (RDNA 3 and 4). Where it is
//! not (an RX 6800: every one refused, 180 to 1,490 a frame) the twin was a
//! null view and its program read zeros: the mesh programs took instance 0
//! for every instance of a level-of-detail list that did not happen to begin
//! on 16 bytes, and plants and props of that level came and went with the
//! lists' lengths.
//!
//! Here such a twin is a raw view of a *mirror*: a buffer in the card's
//! memory that holds the bytes of the view's host buffer 4, 8 or 12 bytes
//! on (the mirror's byte `j` is the buffer's byte `j + by`), in which the
//! view begins on 16 bytes. One mirror per host buffer and distance, as wide
//! as the buffer, made when a twin first needs it and alive as long as the
//! buffer is (it is private data of the buffer, as `crate::port`'s regions
//! are: a slot that still shows the twin never shows freed memory). Nothing
//! of the driver's is read or written.
//!
//! The card copies the views' bytes out of the host buffer into the mirror,
//! so the mirror has what the card has: what the title's CPU wrote (a
//! submission's refreshes are done, and sent up, before its lists run), what
//! shaders wrote, whether or not that ever comes back to title memory
//! (`VICTORY_WC_NO_BACK`), and title memory in place. The copies are made
//!
//! - for a view a draw reads through a table (`crate::draw::readable`): in a
//!   list of ours that runs ahead of the lists of the draw's submission, at
//!   every submission ([`ahead`]: once for all its lists, and again just
//!   ahead of the draw's list where a list before it in the submission
//!   writes the range); and again at the draw's place in its list if that
//!   list itself declared shader writes to the buffer before the draw;
//! - for a view in a slot of the title's heap, which shaders pick by an
//!   index they compute: in the same lists of ours, with the list that runs
//!   the frame's pass over those views all of them (that list's refreshes
//!   bring their buffers up to date), and with every other list that picks,
//!   those made since and those whose buffer a list submitted since
//!   declared shader writes to.
//!
//! shortcuts:
//! - the twin of an unordered access view stays null (what a shader stored
//!   through it would have to come back into the buffer), and so does one of
//!   a view that begins off dwords;
//! - what shaders write through a view picked by index that nothing declares
//!   reaches the mirror with the next copy of the range, not before; a list
//!   that picks does not copy again behind its own writes;
//! - a table's view the shader reads without naming it is not brought up to
//!   date (nor is its buffer), so nothing is copied for it;
//! - a copy at a draw's place waits for all the list recorded before it, as
//!   the title's own buffer copies at their place do (`place`); a list that
//!   writes and reads the same ranges by turns pays for each
//!   (`VICTORY_RAW_SKEW_PLACED=0` leaves those out);
//! - a mirror is as wide as its buffer (`VICTORY_RAW_SKEW_MB`, 1024 when
//!   unset, bounds them all; past it twins are null as before).

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Weak};

use super::*;
use crate::shadow::Shadow;

/// Whether it is on (`VICTORY_RAW_SKEW=1`).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_RAW_SKEW").is_some_and(|v| v == "1"))
}

/// The most bytes of mirrors alive at a time (`VICTORY_RAW_SKEW_MB`).
fn most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| std::env::var("VICTORY_RAW_SKEW_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(1024) << 20)
}

/// What a host buffer keeps its mirrors under: 4, 8 and 12 bytes on.
const KEYS: [windows::core::GUID; 3] = [
    windows::core::GUID::from_u128(0x6f2d1c54_8a0b_4e37_9b61_52c1a7e3d004),
    windows::core::GUID::from_u128(0x6f2d1c54_8a0b_4e37_9b61_52c1a7e3d008),
    windows::core::GUID::from_u128(0x6f2d1c54_8a0b_4e37_9b61_52c1a7e3d00c),
];

/// Every mirror and its bytes, held here until its buffer is gone
/// ([`line`] looks), so that the last reference is never let go inside the
/// buffer's own release.
static MIRRORS: Mutex<Vec<(ID3D12Resource, u64)>> = Mutex::new(Vec::new());

/// The bytes of [`MIRRORS`].
static BYTES: AtomicU64 = AtomicU64::new(0);

/// Since the last frame line: twins made on a mirror; left null because the
/// view begins off dwords, for want of room or memory, because it is an
/// unordered access view; ranges copied ahead of lists, their bytes, the
/// lists of ours that did it; ranges copied at a draw's place, their bytes.
static STATS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
const SERVED: usize = 0;
const OFF_DWORDS: usize = 1;
const NO_ROOM: usize = 2;
const UNORDERED: usize = 3;
const AHEAD: usize = 4;
const AHEAD_BYTES: usize = 5;
const AHEAD_LISTS: usize = 6;
const PLACED: usize = 7;
const PLACED_BYTES: usize = 8;

fn count(what: usize, n: u64) {
    STATS[what].fetch_add(n, Ordering::Relaxed);
}

/// The mirror of `parent` for views that begin `by` bytes past 16, if it
/// was made.
fn held(parent: &ID3D12Resource, by: u32) -> Option<ID3D12Resource> {
    let key = KEYS.get((by / 4).checked_sub(1)? as usize)?;
    let mut raw = std::ptr::null_mut::<std::ffi::c_void>();
    let mut size = size_of::<*mut std::ffi::c_void>() as u32;
    // SAFETY: a live resource; `raw` takes one pointer. An interface kept as
    // private data comes back with a reference of its own.
    unsafe { parent.GetPrivateData(key, &mut size, Some((&raw mut raw).cast())) }.ok()?;
    if raw.is_null() {
        return None;
    }
    // SAFETY: that reference.
    let unknown = unsafe { windows::core::IUnknown::from_raw(raw) };
    unknown.cast().ok()
}

/// [`held`], made if it was not; `None` past the budget or without memory.
fn mirror(shadow: &Arc<Shadow>, by: u32) -> Option<ID3D12Resource> {
    let parent = &shadow.buffer;
    if let Some(made) = held(parent, by) {
        return Some(made);
    }
    let key = KEYS.get((by / 4).checked_sub(1)? as usize)?;
    let mut all = MIRRORS.lock().unwrap_or_else(|e| e.into_inner());
    // (Another thread made it meanwhile.)
    if let Some(made) = held(parent, by) {
        return Some(made);
    }
    let width = shadow.width();
    if BYTES.load(Ordering::Relaxed) + width > most() {
        count(NO_ROOM, 1);
        return None;
    }
    let Some(made) = host().and_then(|h| h.uav_buffer(width)) else {
        count(NO_ROOM, 1);
        return None;
    };
    name(&made, || format!("a host buffer's bytes {by} on"));
    // SAFETY: live objects; the buffer takes a reference of its own.
    if let Err(e) = unsafe { parent.SetPrivateDataInterface(key, &made) } {
        tracing::warn!(error = %e, "a skewed mirror could not be kept with its buffer");
        count(NO_ROOM, 1);
        return None;
    }
    BYTES.fetch_add(width, Ordering::Relaxed);
    all.push((made.clone(), width));
    Some(made)
}

/// The twin this thread made last on a mirror ([`twin`]), for the slot it
/// goes to ([`slot_twin`]): the host copy, the distance, and the bytes of
/// the host buffer it shows.
struct Made {
    shadow: Weak<Shadow>,
    by: u32,
    from: u64,
    to: u64,
}

thread_local! {
    static MADE: std::cell::Cell<Option<Made>> = const { std::cell::Cell::new(None) };
}

/// Makes at `at` the raw twin of a view of `shadow`'s buffer that begins
/// `by` bytes past dword `first` (on 16 bytes) and ends `count` dwords from
/// `first` (`crate::descriptor::host::twin_window`): a raw view of the
/// buffer's mirror. False if it cannot (the caller makes a null view).
pub(crate) fn twin(shadow: &Arc<Shadow>, at: D3D12_CPU_DESCRIPTOR_HANDLE, first: u64, count: u32, by: u32) -> bool {
    MADE.set(None);
    if by == 0 || by >= 16 || !by.is_multiple_of(4) || !first.is_multiple_of(4) || count <= by / 4 {
        self::count(OFF_DWORDS, 1);
        return false;
    }
    let (from, to) = (first * 4 + u64::from(by), (first + u64::from(count)) * 4);
    if to > shadow.width() {
        self::count(OFF_DWORDS, 1);
        return false;
    }
    let (Some(host), Some(mirror)) = (host(), mirror(shadow, by)) else {
        return false;
    };
    let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV {
                // The mirror's bytes begin `by` later: the view's first
                // byte, `from` in the buffer, is byte `from - by` of it.
                FirstElement: first,
                NumElements: count - by / 4,
                StructureByteStride: 0,
                Flags: D3D12_BUFFER_SRV_FLAG_RAW,
            },
        },
    };
    // SAFETY: a live buffer that holds the range, and a slot of our heaps.
    unsafe { host.device.CreateShaderResourceView(&mirror, Some(&desc), at) };
    shadow.skew_made();
    self::count(SERVED, 1);
    MADE.set(Some(Made { shadow: Arc::downgrade(shadow), by, from, to }));
    true
}

/// An unordered access view's twin that does not begin on 16 bytes was left
/// null (for the frame line).
pub(crate) fn unordered_null() {
    count(UNORDERED, 1);
}

/// What this thread's last twin was is of no use to a slot (a recording's
/// own views: draws bring them up to date, [`HostList::skew_read`]).
pub(crate) fn forget_made() {
    MADE.set(None);
}

/// A slot of the title's in a view heap whose raw twin is on a mirror.
struct Slot {
    shadow: Weak<Shadow>,
    by: u32,
    from: u64,
    to: u64,
    /// One more than the copy's [`Shadow::skew_writes`] when the range was
    /// last copied ahead of a list; 0: not yet.
    copied: u64,
}

/// Those slots, by heap (its address) and index, and how many there are.
static SLOTS: Mutex<Option<std::collections::HashMap<(usize, u32), Slot>>> = Mutex::new(None);
static SLOTS_NOW: AtomicU64 = AtomicU64::new(0);

/// Slot `index` (one of the title's) of view heap `heap` took the raw twin
/// this thread made last, if `made`; or has another twin, or none.
pub(crate) fn slot_twin(heap: usize, index: u32, made: bool) {
    let Some(twin) = MADE.take().filter(|_| made) else {
        return slot_cleared(heap, index);
    };
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    let slots = slots.get_or_insert_with(Default::default);
    slots.insert((heap, index), Slot { shadow: twin.shadow, by: twin.by, from: twin.from, to: twin.to, copied: 0 });
    SLOTS_NOW.store(slots.len() as u64, Ordering::Relaxed);
}

/// The raw twin of slot `index` of view heap `heap` is on no mirror (any
/// more).
pub(crate) fn slot_cleared(heap: usize, index: u32) {
    if SLOTS_NOW.load(Ordering::Relaxed) == 0 {
        return;
    }
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slots) = slots.as_mut()
        && slots.remove(&(heap, index)).is_some()
    {
        SLOTS_NOW.store(slots.len() as u64, Ordering::Relaxed);
    }
}

/// A range of a mirror that draws of a recording read: bytes `[from, to)`
/// of `parent` go to the mirror's `[from - by, to - by)`.
struct Read {
    parent: ID3D12Resource,
    mirror: ID3D12Resource,
    by: u32,
    /// The recording declared shader writes over the range since it was
    /// last copied at a draw's place (or, never copied there, at all).
    stale: bool,
}

/// What a recording does with mirrors, kept with its steps until its reset.
#[derive(Default)]
pub(super) struct Uses {
    /// By (mirror, from, to).
    reads: std::collections::HashMap<(usize, u64, u64), Read>,
    /// The ranges of buffers with a mirror (the buffer, from, to) that the
    /// recording declared shader writes to so far.
    wrote: Vec<(usize, u64, u64)>,
    /// Their host copies.
    writes: Vec<Arc<Shadow>>,
    /// View heaps whose slots its shaders pick by index, and whether it is
    /// the list that runs the frame's pass over them.
    picks: Vec<(usize, bool)>,
    /// Buffers and mirrors the copies ahead of its submissions name.
    kept: Vec<ID3D12Resource>,
    /// It runs a shader that may store through views it picks.
    stores: bool,
}

/// A copy the card makes: the mirror, the buffer, the distance, the bytes of
/// the buffer.
type Due = (ID3D12Resource, ID3D12Resource, u32, u64, u64);

/// Records `copies` in `list`, behind all that was recorded before and ahead
/// of all that follows.
///
/// # Safety
/// An open list; the buffers are alive until it has run.
unsafe fn record(host: &Host, list: &ID3D12GraphicsCommandList, copies: &[Due]) {
    // SAFETY: the caller's; every range lies in its buffer ([`twin`]: a
    // mirror is as wide as its buffer).
    unsafe {
        place::wait_for_all(host, list);
        for (mirror, parent, by, from, to) in copies {
            list.CopyBufferRegion(mirror, from - u64::from(*by), parent, *from, to - from);
        }
        place::wait_for_all(host, list);
    }
}

/// Whether a range a draw reads behind its own list's shader writes is
/// copied again at the draw's place (`VICTORY_RAW_SKEW_PLACED=0`: not, the
/// copy ahead of the list is all; for measuring what those copies cost).
fn placed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_RAW_SKEW_PLACED").is_none_or(|v| v != "0"))
}

impl HostList {
    /// A draw of this recording reads `[address, address + len)` of
    /// `shadow`'s buffer through a table's view (`crate::draw::readable`,
    /// behind the range's refresh). If the view's raw twin is on a mirror,
    /// the range is copied there ahead of the list at every submission
    /// ([`ahead`]), and here, at the draw's place, if the
    /// recording declared shader writes over it since it was last copied.
    pub(crate) fn skew_read(&self, shadow: &Arc<Shadow>, address: u64, len: u64) {
        if shadow.offset_in(address).is_none() {
            return;
        }
        let from = shadow.offset(address);
        let by = (from % 16) as u32;
        if by == 0 || !by.is_multiple_of(4) {
            return;
        }
        let to = (from + len).next_multiple_of(4).min(shadow.width() & !3);
        let Some(mirror) = held(&shadow.buffer, by).filter(|_| to > from) else {
            return;
        };
        let here = {
            let mut deferred = self.deferred();
            let uses = &mut deferred.skew;
            let parent = shadow.buffer.as_raw() as usize;
            let written = uses.wrote.iter().any(|&(p, a, e)| p == parent && a < to && e > from);
            let read = uses.reads.entry((mirror.as_raw() as usize, from, to)).or_insert_with(|| Read {
                parent: shadow.buffer.clone(),
                mirror: mirror.clone(),
                by,
                stale: written,
            });
            std::mem::take(&mut read.stale)
        };
        if here && placed() && let Some(host) = host() {
            // SAFETY: an open list; the recording holds both buffers.
            unsafe { record(host, &self.list, &[(mirror, shadow.buffer.clone(), by, from, to)]) };
            count(PLACED, 1);
            count(PLACED_BYTES, to - from);
        }
    }

    /// Shaders of this recording may write `[address, address + len)` of
    /// `shadow`'s buffer from here on (`Shadow::gpu_writes`, for a copy
    /// with a mirror): what the recording reads of it through a mirror
    /// behind this is copied again at its place.
    pub(crate) fn skew_wrote(&self, shadow: &Arc<Shadow>, address: u64, len: u64) {
        /// The ranges kept apart for a recording; more are kept as one.
        const APART: usize = 32;
        let from = shadow.offset(address.max(shadow.span().0));
        let to = from.saturating_add(len).min(shadow.width());
        let parent = shadow.buffer.as_raw() as usize;
        let read = {
            let mut deferred = self.deferred();
            let uses = &mut deferred.skew;
            if !uses.writes.iter().any(|s| Arc::ptr_eq(s, shadow)) {
                uses.writes.push(shadow.clone());
            }
            if !uses.wrote.iter().any(|&(p, a, e)| p == parent && a <= from && to <= e) {
                if uses.wrote.len() >= APART {
                    let (mut a, mut e) = (from, to);
                    uses.wrote.retain(|&(p, f, t)| {
                        if p == parent {
                            (a, e) = (a.min(f), e.max(t));
                        }
                        p != parent
                    });
                    uses.wrote.push((parent, a, e));
                } else {
                    uses.wrote.push((parent, from, to));
                }
            }
            let mut read = false;
            for (key, r) in uses.reads.iter_mut() {
                if !r.stale && r.parent.as_raw() as usize == parent && key.1 < to && key.2 > from {
                    r.stale = true;
                    read = true;
                }
            }
            read
        };
        // A table read before is gone through again at its next draw.
        if read && placed() {
            self.changed_something();
        }
    }

    /// This recording runs a shader that picks buffers from view heap `heap`
    /// (its address) by an index it computes; `pass`: it is the list that
    /// runs the frame's pass over the heap's buffer views.
    pub(crate) fn skew_picks(&self, heap: usize, pass: bool) {
        let mut deferred = self.deferred();
        match deferred.skew.picks.iter_mut().find(|p| p.0 == heap) {
            Some(pick) => pick.1 |= pass,
            None => deferred.skew.picks.push((heap, pass)),
        }
    }

    /// This recording runs a shader that may store to buffers through views
    /// it picks from the heap (`crate::picked::may_pick`): which, nothing
    /// says, so what was copied for the lists of its submission is not taken
    /// for good behind it ([`ahead`]).
    pub(crate) fn skew_stores(&self) {
        self.deferred().skew.stores = true;
    }

    /// Records `copies` in the list of ours this list keeps for them; the
    /// recording holds their buffers until its reset.
    fn skew_record(&self, host: &Host, copies: &[Due]) -> Option<ID3D12CommandList> {
        if copies.is_empty() {
            return None;
        }
        {
            // (Until the reset: a submission in the air may still run them.)
            let mut deferred = self.deferred();
            let kept = &mut deferred.skew.kept;
            for buffer in copies.iter().flat_map(|c| [&c.0, &c.1]) {
                if !kept.iter().any(|k| k.as_raw() == buffer.as_raw()) {
                    kept.push(buffer.clone());
                }
            }
        }
        let mut held = self.skew_list.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_none() {
            *held = take_prelude();
        }
        let Some((allocator, list)) = held.as_ref() else {
            fail(format_args!("no host list to bring skewed mirrors up to date"));
        };
        // SAFETY: the list is not executing (it ran ahead of a submission of
        // this list, and every one of those is waited for before the next);
        // the recording holds the buffers until its reset.
        let recorded = unsafe {
            allocator.Reset().and_then(|()| {
                list.Reset(allocator, None)?;
                record(host, list, copies);
                list.Close()
            })
        };
        if let Err(e) = recorded {
            fail(format_args!("a list that brings skewed mirrors up to date did not record ({e})"));
        }
        count(AHEAD, copies.len() as u64);
        count(AHEAD_BYTES, copies.iter().map(|c| c.4 - c.3).sum());
        count(AHEAD_LISTS, 1);
        list.cast().ok()
    }
}

/// Ranges in order, none touching another.
type Ranges = Vec<(u64, u64)>;

/// Whether `ranges` hold all of `[from, to)`.
fn holds(ranges: &Ranges, from: u64, to: u64) -> bool {
    ranges.iter().any(|&(a, e)| a <= from && to <= e)
}

/// `[from, to)` joins `ranges`.
fn join(ranges: &mut Ranges, from: u64, to: u64) {
    let (mut from, mut to) = (from, to);
    ranges.retain(|&(a, e)| {
        let touches = a <= to && from <= e;
        if touches {
            (from, to) = (from.min(a), to.max(e));
        }
        !touches
    });
    let at = ranges.partition_point(|r| r.0 < from);
    ranges.insert(at, (from, to));
}

/// `[from, to)` leaves `ranges`.
fn cut(ranges: &mut Ranges, from: u64, to: u64) {
    let mut rest = Vec::with_capacity(ranges.len() + 1);
    for &(a, e) in ranges.iter() {
        if e <= from || a >= to {
            rest.push((a, e));
            continue;
        }
        if a < from {
            rest.push((a, from));
        }
        if to < e {
            rest.push((to, e));
        }
    }
    *ranges = rest;
}

/// The copies of one list of ours, joined where they lie on or near one
/// another in the same mirror (what lies between is the buffer's too: a
/// mirror's bytes are never anything else).
fn joined(mut copies: Vec<Due>) -> Vec<Due> {
    /// The most bytes between two that are copied as one.
    const NEAR: u64 = 4096;
    copies.sort_by_key(|c| (c.0.as_raw() as usize, c.3));
    let mut out: Vec<Due> = Vec::with_capacity(copies.len());
    for copy in copies {
        match out.last_mut() {
            Some(last) if last.0.as_raw() == copy.0.as_raw() && copy.3 <= last.4 + NEAR => last.4 = last.4.max(copy.4),
            _ => out.push(copy),
        }
    }
    out
}

/// At submission, ahead of the steps of `runs` (the submission's lists in
/// the order they run): the lists of ours that bring up to date the ranges
/// of mirrors they read (see the file). One that runs ahead of them all, and
/// for each of `runs` one that runs just ahead of it (`None` mostly).
///
/// A range is copied once for the submission, ahead of all its lists,
/// unless a list of it that runs before the reader declared shader writes
/// over the range, or may store through views it picks
/// ([`HostList::skew_stores`]): then it is copied (again) just ahead of the
/// reader. That is what the readers would find in the buffer itself:
/// - a submission's refreshes are all done, and sent up, before the first
///   of its lists runs, so between its lists only shaders change a host
///   copy;
/// - title memory in place is the title's to write at any time, and is read
///   by the card when a list runs: the title does not write what lists it
///   has submitted still read (the lists of one submission were all
///   submitted before it was prepared).
pub(super) fn ahead(runs: &[&HostList]) -> (Option<ID3D12CommandList>, Vec<Option<ID3D12CommandList>>) {
    let mut lists: Vec<Option<ID3D12CommandList>> = runs.iter().map(|_| None).collect();
    let Some(host) = host() else {
        return (None, lists);
    };
    // By mirror: its buffer, and the ranges (of the buffer) it has as the
    // lists so far leave the buffer.
    let mut good: std::collections::HashMap<usize, (usize, Ranges)> = Default::default();
    // What the lists so far declared shader writes to (buffer, from, to),
    // and whether one of them may store through views it picks.
    let mut wrote: Vec<(usize, u64, u64)> = Vec::new();
    let mut stored = false;
    let mut front: Vec<Due> = Vec::new();
    for (run, list) in runs.iter().enumerate() {
        let mut own: Vec<Due> = Vec::new();
        {
            let deferred = list.deferred();
            let uses = &deferred.skew;
            if uses.reads.is_empty() && uses.picks.is_empty() && uses.writes.is_empty() && !uses.stores {
                continue;
            }
            let mut due = |copy: Due| {
                let (mirror, parent) = (copy.0.as_raw() as usize, copy.1.as_raw() as usize);
                let ranges = &mut good.entry(mirror).or_insert_with(|| (parent, Vec::new())).1;
                if holds(ranges, copy.3, copy.4) {
                    return;
                }
                join(ranges, copy.3, copy.4);
                // Ahead of them all if no list before this one changed it.
                let changed = stored || wrote.iter().any(|&(p, a, e)| p == parent && a < copy.4 && e > copy.3);
                if changed { own.push(copy) } else { front.push(copy) }
            };
            for (key, read) in &uses.reads {
                due((read.mirror.clone(), read.parent.clone(), read.by, key.1, key.2));
            }
            if !uses.picks.is_empty() && SLOTS_NOW.load(Ordering::Relaxed) != 0 {
                let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
                for (&(heap, _), slot) in slots.iter_mut().flat_map(|slots| slots.iter_mut()) {
                    let Some(&(_, pass)) = uses.picks.iter().find(|p| p.0 == heap) else {
                        continue;
                    };
                    // (Its copy is gone: the title let the buffer go, and
                    // nothing of ours brings it up to date any more.)
                    let Some(shadow) = slot.shadow.upgrade() else {
                        continue;
                    };
                    let now = shadow.skew_writes() + 1;
                    if !pass && slot.copied == now {
                        continue;
                    }
                    let Some(mirror) = held(&shadow.buffer, slot.by) else {
                        continue;
                    };
                    slot.copied = now;
                    due((mirror, shadow.buffer.clone(), slot.by, slot.from, slot.to));
                }
            }
            // Behind this list the buffers its shaders write are other than
            // their mirrors have them.
            for shadow in &uses.writes {
                shadow.skew_written();
            }
            for &(parent, from, to) in &uses.wrote {
                wrote.push((parent, from, to));
                for (p, ranges) in good.values_mut() {
                    if *p == parent {
                        cut(ranges, from, to);
                    }
                }
            }
            if uses.stores {
                stored = true;
                good.clear();
            }
        }
        lists[run] = list.skew_record(host, &joined(own));
    }
    let front = runs.first().and_then(|first| first.skew_record(host, &joined(front)));
    (front, lists)
}

/// With the frame line: what the mirrors did per frame over `frames`, and
/// what there is of them; mirrors whose buffer is gone are let go. Nothing
/// while the switch is off.
pub(crate) fn line(frames: f64) {
    if !on() {
        return;
    }
    let gone: Vec<ID3D12Resource> = {
        let mut all = MIRRORS.lock().unwrap_or_else(|e| e.into_inner());
        let mut gone = Vec::new();
        all.retain(|(mirror, width)| {
            // (Ours is the only reference left: its buffer was released.)
            let alive = references(mirror) > 1;
            if !alive {
                BYTES.fetch_sub(*width, Ordering::Relaxed);
                gone.push(mirror.clone());
            }
            alive
        });
        gone
    };
    let mirrors = MIRRORS.lock().unwrap_or_else(|e| e.into_inner()).len();
    // A submission in the air may still read them.
    retire_resources(gone.into_iter());
    let s = [0, 1, 2, 3, 4, 5, 6, 7, 8].map(|i| STATS[i].swap(0, Ordering::Relaxed) as f64 / frames);
    tracing::info!(
        "raw twins that do not begin on 16 bytes, on skewed mirrors (VICTORY_RAW_SKEW=1), per frame: {:.1} made on a mirror; left null: {:.1} off dwords, {:.1} for want of room (VICTORY_RAW_SKEW_MB) or memory, {:.1} unordered access views; copied ahead of lists {:.1} ranges, {:.2} MB, in {:.1} lists of ours; at a draw's place behind its list's shader writes {:.1} ranges, {:.2} MB; now {mirrors} mirrors, {} MB in the card's memory, {} slots of the title's heap shown through one",
        s[SERVED],
        s[OFF_DWORDS],
        s[NO_ROOM],
        s[UNORDERED],
        s[AHEAD],
        s[AHEAD_BYTES] / 1e6,
        s[AHEAD_LISTS],
        s[PLACED],
        s[PLACED_BYTES] / 1e6,
        BYTES.load(Ordering::Relaxed) >> 20,
        SLOTS_NOW.load(Ordering::Relaxed),
    );
}
