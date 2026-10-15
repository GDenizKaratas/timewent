//! What a view or export covers (DESIGN §11.10 `Range`) and how a session is stored.

use serde::{Deserialize, Serialize};

/// A tracking session as stored (DESIGN §12, DESIGN §11.10 `SessionMeta`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: i64,
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
}

/// Which samples a view covers (DESIGN §11.10 `Range`, DESIGN §11.10). Resolving `Today` / `Week` to
/// timestamps needs a clock and time zone, so that happens outside core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Range {
    Session {
        id: i64,
    },
    Today,
    /// Local Monday 00:00 → now.
    Week,
    /// Every session ever recorded (DESIGN §10: "download all").
    All,
    /// A calendar month: 0 = this month (to now), -1 = last month, …
    Month {
        offset: i32,
    },
    /// Inclusive local dates `YYYY-MM-DD`.
    Between {
        from: String,
        to: String,
    },
}

impl Range {
    /// Spans days: the report lists days instead of sessions.
    pub fn is_multi_day(&self) -> bool {
        matches!(
            self,
            Range::Week | Range::All | Range::Month { .. } | Range::Between { .. }
        )
    }

    /// The report's `range.kind` token.
    pub fn kind(&self) -> &'static str {
        match self {
            Range::Session { .. } => "session",
            Range::Today => "today",
            Range::Week => "week",
            Range::All => "all",
            Range::Month { .. } => "month",
            Range::Between { .. } => "between",
        }
    }
}

/// `YYYY-MM-DD` → (year, month, day), validated against the calendar.
pub fn parse_date(s: &str) -> Option<(i32, u32, u32)> {
    let mut parts = s.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let all_digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    if !(all_digits(y) && all_digits(m) && all_digits(d)) {
        return None;
    }
    let (y, m, d): (i32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (1..=days).contains(&d).then_some((y, m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_serializes_with_kind_tag() {
        assert_eq!(
            serde_json::to_value(Range::Session { id: 3 }).expect("ser"),
            serde_json::json!({"kind": "session", "id": 3})
        );
        assert_eq!(
            serde_json::to_value(Range::Today).expect("ser"),
            serde_json::json!({"kind": "today"})
        );
        assert_eq!(
            serde_json::to_value(Range::Week).expect("ser"),
            serde_json::json!({"kind": "week"})
        );
        let back: Range = serde_json::from_str(r#"{"kind":"week"}"#).expect("parse");
        assert_eq!(back, Range::Week);
        assert_eq!(
            serde_json::to_value(Range::All).expect("ser"),
            serde_json::json!({"kind": "all"})
        );
    }

    #[test]
    fn month_and_between_match_the_ipc_contract() {
        let m: Range = serde_json::from_str(r#"{"kind":"month","offset":-1}"#).expect("month");
        assert_eq!(m, Range::Month { offset: -1 });
        let b: Range =
            serde_json::from_str(r#"{"kind":"between","from":"2026-10-01","to":"2026-10-15"}"#)
                .expect("between");
        assert_eq!(
            b,
            Range::Between {
                from: "2026-10-01".into(),
                to: "2026-10-15".into()
            }
        );
        assert_eq!((m.kind(), b.kind()), ("month", "between"));
        assert!(m.is_multi_day() && b.is_multi_day() && Range::Week.is_multi_day());
        assert!(!Range::Today.is_multi_day() && !Range::Session { id: 1 }.is_multi_day());
    }

    #[test]
    fn dates_are_validated_against_the_calendar() {
        assert_eq!(parse_date("2026-10-15"), Some((2026, 10, 15)));
        assert_eq!(parse_date("2024-02-29"), Some((2024, 2, 29)));
        for bad in [
            "2026-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-1-01",
            "26-10-01",
            "2026-10-32",
            "2026-10-01x",
            "2026-10",
            "",
            "+026-10-01",
        ] {
            assert_eq!(parse_date(bad), None, "{bad}");
        }
    }
}
