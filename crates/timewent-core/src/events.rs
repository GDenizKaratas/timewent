//! Screen and power transitions (DESIGN §3.4): the tracker stores no samples while the screen
//! is off or locked, and writes an event on every transition instead. Core turns the holes
//! those events explain into `screen_off` / `asleep` segments; any other hole stays a gap.

use serde::{Deserialize, Serialize};

use crate::segment::SegmentKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    ScreenOff,
    ScreenOn,
    Locked,
    Unlocked,
    Sleep,
    Wake,
}

impl EventKind {
    pub const ALL: [EventKind; 6] = [
        EventKind::ScreenOff,
        EventKind::ScreenOn,
        EventKind::Locked,
        EventKind::Unlocked,
        EventKind::Sleep,
        EventKind::Wake,
    ];

    /// The stored token (`screen_off`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::ScreenOff => "screen_off",
            EventKind::ScreenOn => "screen_on",
            EventKind::Locked => "locked",
            EventKind::Unlocked => "unlocked",
            EventKind::Sleep => "sleep",
            EventKind::Wake => "wake",
        }
    }

    pub fn parse(s: &str) -> Option<EventKind> {
        EventKind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// One transition, as observed by the tracker at `ts_ms` (unix ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub ts_ms: i64,
    pub kind: EventKind,
}

/// Which pair of events an interval comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pair {
    Display,
    Lock,
    Sleep,
}

fn pair_of(kind: EventKind) -> (Pair, bool) {
    match kind {
        EventKind::ScreenOff => (Pair::Display, true),
        EventKind::ScreenOn => (Pair::Display, false),
        EventKind::Locked => (Pair::Lock, true),
        EventKind::Unlocked => (Pair::Lock, false),
        EventKind::Sleep => (Pair::Sleep, true),
        EventKind::Wake => (Pair::Sleep, false),
    }
}

/// Closed intervals bounded by an opening and a closing event: off/locked → on/unlocked is
/// screen off, sleep → wake is asleep. An opening without its closing explains nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Offline {
    /// `(start_ms, end_ms, kind)`, kind `ScreenOff` or `Asleep`.
    intervals: Vec<(i64, i64, SegmentKind)>,
}

impl Offline {
    pub(crate) fn from_events(events: &[Event]) -> Offline {
        let mut sorted: Vec<&Event> = events.iter().collect();
        sorted.sort_by_key(|e| e.ts_ms);
        let mut open: [Option<i64>; 3] = [None; 3];
        let mut intervals = Vec::new();
        for e in sorted {
            let (pair, opens) = pair_of(e.kind);
            let slot = &mut open[pair as usize];
            if opens {
                // A repeated opening keeps the earliest one.
                slot.get_or_insert(e.ts_ms);
            } else if let Some(start) = slot.take() {
                if e.ts_ms > start {
                    let kind = match pair {
                        Pair::Sleep => SegmentKind::Asleep,
                        Pair::Display | Pair::Lock => SegmentKind::ScreenOff,
                    };
                    intervals.push((start, e.ts_ms, kind));
                }
            }
        }
        Offline { intervals }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.intervals.is_empty()
    }

    /// The hole `[start, end)` between two sample blocks, cut into pieces of kind `Asleep`
    /// (inside sleep → wake), `ScreenOff` (inside off → on) or `Gap` (nothing explains it).
    /// Unexplained slivers no longer than `max_sliver_ms` (the gap threshold: such a jump is
    /// never a gap on its own) join a neighbouring piece, so event timing jitter leaves no
    /// crumbs. Chronological, non-empty, tiling `[start, end)` exactly.
    pub(crate) fn split(
        &self,
        start: i64,
        end: i64,
        max_sliver_ms: i64,
    ) -> Vec<(i64, i64, SegmentKind)> {
        if end <= start {
            return Vec::new();
        }
        let mut cuts: Vec<i64> = vec![start, end];
        for &(a, b, _) in &self.intervals {
            for t in [a, b] {
                if t > start && t < end {
                    cuts.push(t);
                }
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut pieces: Vec<(i64, i64, SegmentKind)> = Vec::new();
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let inside = |k: SegmentKind| {
                self.intervals
                    .iter()
                    .any(|&(s, e, kind)| kind == k && s <= a && b <= e)
            };
            let kind = if inside(SegmentKind::Asleep) {
                SegmentKind::Asleep
            } else if inside(SegmentKind::ScreenOff) {
                SegmentKind::ScreenOff
            } else {
                SegmentKind::Gap
            };
            push_merged(&mut pieces, (a, b, kind));
        }
        // Absorb short unexplained slivers into an explained neighbour (previous first).
        let mut out: Vec<(i64, i64, SegmentKind)> = Vec::new();
        let n = pieces.len();
        let mut i = 0;
        while i < n {
            let p = pieces[i];
            let sliver = p.2 == SegmentKind::Gap && p.1 - p.0 <= max_sliver_ms && n > 1;
            if sliver {
                if let Some(prev) = out.last_mut() {
                    prev.1 = p.1;
                } else if let Some(next) = pieces.get_mut(i + 1) {
                    next.0 = p.0;
                }
            } else {
                push_merged(&mut out, p);
            }
            i += 1;
        }
        out
    }
}

fn push_merged(out: &mut Vec<(i64, i64, SegmentKind)>, p: (i64, i64, SegmentKind)) {
    match out.last_mut() {
        Some(last) if last.2 == p.2 && last.1 == p.0 => last.1 = p.1,
        _ => out.push(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use EventKind::*;
    use SegmentKind::{Asleep, Gap, ScreenOff as Off};

    fn ev(ts_ms: i64, kind: EventKind) -> Event {
        Event { ts_ms, kind }
    }

    fn split(events: &[Event], start: i64, end: i64) -> Vec<(i64, i64, SegmentKind)> {
        Offline::from_events(events).split(start, end, 5_000)
    }

    #[test]
    fn kinds_round_trip_as_snake_case_tokens() {
        for k in EventKind::ALL {
            assert_eq!(EventKind::parse(k.as_str()), Some(k));
            assert_eq!(
                serde_json::to_value(k).expect("json"),
                serde_json::json!(k.as_str())
            );
        }
        assert_eq!(EventKind::parse("nap"), None);
    }

    #[test]
    fn no_events_leave_the_hole_a_gap() {
        assert_eq!(split(&[], 0, 60_000), [(0, 60_000, Gap)]);
    }

    #[test]
    fn off_to_on_is_screen_off() {
        let e = [ev(10_000, ScreenOff), ev(70_000, ScreenOn)];
        assert_eq!(split(&e, 10_000, 70_000), [(10_000, 70_000, Off)]);
    }

    #[test]
    fn locked_counts_as_screen_off() {
        let e = [ev(0, Locked), ev(90_000, Unlocked)];
        assert_eq!(split(&e, 0, 90_000), [(0, 90_000, Off)]);
    }

    #[test]
    fn sleep_inside_screen_off_is_asleep_and_the_rest_screen_off() {
        let e = [
            ev(0, ScreenOff),
            ev(60_000, Sleep),
            ev(3_660_000, Wake),
            ev(3_700_000, ScreenOn),
        ];
        assert_eq!(
            split(&e, 0, 3_700_000),
            [
                (0, 60_000, Off),
                (60_000, 3_660_000, Asleep),
                (3_660_000, 3_700_000, Off)
            ]
        );
    }

    #[test]
    fn an_opening_without_its_closing_explains_nothing() {
        // Crash while the screen was off: no screen_on ever came.
        assert_eq!(split(&[ev(0, ScreenOff)], 0, 60_000), [(0, 60_000, Gap)]);
        assert_eq!(split(&[ev(0, ScreenOn)], 0, 60_000), [(0, 60_000, Gap)]);
    }

    #[test]
    fn unexplained_time_inside_a_hole_stays_a_gap() {
        // Screen off for a minute, then the app was not running for ten.
        let e = [ev(0, ScreenOff), ev(60_000, ScreenOn)];
        assert_eq!(
            split(&e, 0, 660_000),
            [(0, 60_000, Off), (60_000, 660_000, Gap)]
        );
    }

    #[test]
    fn timing_slivers_join_the_explained_piece() {
        // The event lands 40 ms after the hole starts and 30 ms before the next sample.
        let e = [ev(1_040, ScreenOff), ev(59_970, ScreenOn)];
        assert_eq!(split(&e, 1_000, 60_000), [(1_000, 60_000, Off)]);
    }

    #[test]
    fn events_outside_the_hole_are_clipped() {
        let e = [ev(-5_000, Locked), ev(100_000, Unlocked)];
        assert_eq!(split(&e, 0, 30_000), [(0, 30_000, Off)]);
        assert!(split(&e, 30_000, 30_000).is_empty());
    }
}
