//! Counts for the log's lines that many threads add to.
//!
//! A count all threads add to at once is a line of memory they hand round
//! at every event: the constant buffers of a frame's tables are counted
//! 13,500 times, its draws and dispatches 9,000 times, by ten threads
//! translating lists. Here each thread counts for itself and adds what it
//! has to the shared counts every [`EVERY`] events, and when it ends (the
//! thread's value is dropped then). A line is short of at most that many
//! events a thread, which a thread that stops counting keeps until it
//! counts again or ends; nothing is lost.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Events a thread counts before it adds them to the shared counts.
const EVERY: u32 = 256;

/// A thread's share of `N` shared counts.
pub(crate) struct Tally<const N: usize> {
    shared: &'static [AtomicU64; N],
    mine: Cell<[u64; N]>,
    events: Cell<u32>,
}

impl<const N: usize> Tally<N> {
    pub(crate) fn new(shared: &'static [AtomicU64; N]) -> Self {
        Tally { shared, mine: Cell::new([0; N]), events: Cell::new(0) }
    }

    /// Adds `n` to count `which`.
    pub(crate) fn add(&self, which: usize, n: u64) {
        let mut mine = self.mine.get();
        mine[which] += n;
        self.mine.set(mine);
        let events = self.events.get() + 1;
        if events >= EVERY {
            self.flush();
        } else {
            self.events.set(events);
        }
    }

    /// Adds what the thread has counted to the shared counts.
    pub(crate) fn flush(&self) {
        let mine = self.mine.replace([0; N]);
        for (shared, n) in self.shared.iter().zip(mine) {
            if n > 0 {
                shared.fetch_add(n, Relaxed);
            }
        }
        self.events.set(0);
    }
}

impl<const N: usize> Drop for Tally<N> {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tally_adds_everything_it_counted() {
        static SHARED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
        let tally = Tally::new(&SHARED);
        for _ in 0..EVERY - 1 {
            tally.add(0, 1);
        }
        assert_eq!(SHARED[0].load(Relaxed), 0, "not yet");
        tally.add(1, 7);
        assert_eq!((SHARED[0].load(Relaxed), SHARED[1].load(Relaxed)), (u64::from(EVERY) - 1, 7));
        tally.add(0, 3);
        drop(tally);
        assert_eq!(SHARED[0].load(Relaxed), u64::from(EVERY) + 2, "the rest when the thread ends");
    }
}
