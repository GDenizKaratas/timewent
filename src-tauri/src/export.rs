//! Reports over the store (DESIGN §10) and the automatic export of every ended session
//! (DESIGN §11.5). Tauri-free: shared by the engine, the tracking loop and tests.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use timewent_core::{local_date, local_time, parse_date, Event, Lang, Range, Sample, SessionMeta};

use crate::engine::Clock;
use crate::error::{Code, Error, Failure, Result};
use crate::shared::{lock, read, SharedConfig, SharedStore};

/// Events this long before a range still matter: a screen that went off before midnight and
/// came back after it explains the hole at the start of the day.
const EVENT_LOOKBACK_MS: i64 = 86_400_000;

/// What a report needs: the data and the clock. Cheap to clone (shared handles).
#[derive(Clone)]
pub struct Reports {
    pub store: SharedStore,
    pub config: SharedConfig,
    pub clock: Clock,
}

impl Reports {
    /// `[from, to)` for calendar ranges; `None` for a session.
    pub fn bounds(&self, range: &Range, now: i64) -> Result<Option<(i64, i64)>> {
        let c = &self.clock;
        Ok(match range {
            Range::Session { .. } => None,
            Range::Today => Some(((c.day_start_ms)(now), now + 1)),
            Range::Week => Some(((c.week_start_ms)(now), now + 1)),
            Range::All => Some((i64::MIN, i64::MAX)),
            Range::Month { offset } => {
                let (from, to) = (c.month_bounds)(now, *offset);
                Some((from, to.min(now + 1).max(from)))
            }
            Range::Between { from, to } => {
                let date = |s: &str| {
                    parse_date(s).ok_or_else(|| Error::InvalidRange(format!("not a date: {s}")))
                };
                let (a, b) = (date(from)?, date(to)?);
                let (start, end) = (c.dates_bounds)(a, b)
                    .ok_or_else(|| Error::InvalidRange(format!("{to} is before {from}")))?;
                Some((start, end.min(now + 1).max(start)))
            }
        })
    }

    /// The range's samples and the events around them, oldest first. The store lock is held
    /// only to load.
    pub fn load(&self, range: &Range) -> Result<(Vec<Sample>, Vec<Event>)> {
        let now = (self.clock.now_ms)();
        let bounds = self.bounds(range, now)?;
        let store = lock(&self.store);
        let samples = match (range, bounds) {
            (_, Some((from, to))) => store.samples_between(from, to)?,
            (Range::Session { id }, None) => store.samples(*id)?,
            (_, None) => Vec::new(),
        };
        let events = match (samples.first(), samples.last()) {
            (Some(first), Some(last)) => store.events_between(
                first.ts_ms.saturating_sub(EVENT_LOOKBACK_MS),
                last.ts_ms.saturating_add(1),
            )?,
            _ => Vec::new(),
        };
        Ok((samples, events))
    }

    /// The export document (`timewent.report.v3`) as text, exactly what a file holds.
    pub fn text(&self, range: Range, lang: Lang) -> Result<String> {
        let now = (self.clock.now_ms)();
        let (samples, events) = self.load(&range)?;
        let config = read(&self.config).clone();
        let all_sessions = lock(&self.store).sessions(u32::MAX)?;
        let span = match &range {
            Range::Session { id } => all_sessions
                .iter()
                .find(|s| s.id == *id)
                .map_or((now, now), |m| {
                    (m.started_at_ms, m.ended_at_ms.unwrap_or(now))
                }),
            Range::All => (
                samples.first().map_or(now, |s| s.ts_ms),
                samples
                    .last()
                    .map_or(now, |s| s.ts_ms + i64::from(config.poll_interval_ms)),
            ),
            Range::Today | Range::Week => self
                .bounds(&range, now)?
                .map_or((now, now), |(from, _)| (from, now)),
            Range::Month { .. } | Range::Between { .. } => self
                .bounds(&range, now)?
                .map_or((now, now), |(from, to)| (from, to.min(now))),
        };
        // The sessions the range covers, so the report can tell them one by one.
        let sessions: Vec<SessionMeta> = all_sessions
            .into_iter()
            .filter(|m| match &range {
                Range::Session { id } => m.id == *id,
                _ => m.started_at_ms < span.1 && m.ended_at_ms.is_none_or(|e| e > span.0),
            })
            .collect();
        let timezone = (self.clock.timezone)();
        let offset_at = self.clock.offset_at;
        let report = timewent_core::report(&timewent_core::ReportInput {
            range: &range,
            span,
            samples: &samples,
            events: &events,
            sessions: &sessions,
            config: &config,
            lang,
            timezone: &timezone,
            offset_at: &offset_at,
            generated_at_ms: now,
        });
        Ok(timewent_core::json_text(&report)?)
    }
}

/// What `export_status` returns (DESIGN §11.10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ExportStatus {
    pub last_export_path: Option<String>,
    pub last_export_error: Option<Failure>,
}

#[derive(Debug, Default)]
struct ExportState {
    /// `None` = off.
    dir: Option<PathBuf>,
    lang: Lang,
    status: ExportStatus,
}

/// Auto-export of ended sessions: where to, and how the last attempt went.
#[derive(Clone, Default)]
pub struct AutoExport(Arc<Mutex<ExportState>>);

impl AutoExport {
    pub fn configure(&self, dir: Option<PathBuf>, lang: Lang) {
        let mut s = lock(&self.0);
        s.dir = dir;
        s.lang = lang;
    }

    pub fn is_on(&self) -> bool {
        lock(&self.0).dir.is_some()
    }

    pub fn status(&self) -> ExportStatus {
        lock(&self.0).status.clone()
    }

    /// Writes the ended session's report if auto-export is on. In the background unless
    /// `wait` (on quit nothing would be left to finish it). Never fails: the outcome goes
    /// to [`status`](Self::status).
    pub fn session_ended(&self, reports: &Reports, meta: &SessionMeta, wait: bool) {
        let (dir, lang) = {
            let s = lock(&self.0);
            match &s.dir {
                Some(d) => (d.clone(), s.lang),
                None => return,
            }
        };
        let this = self.clone();
        let reports = reports.clone();
        let meta = meta.clone();
        let job = move || {
            let offset = (reports.clock.offset_at)(meta.started_at_ms);
            let result = reports
                .text(Range::Session { id: meta.id }, lang)
                .map_err(|e| Failure::new(Code::Unknown, e.to_string()))
                .and_then(|text| write_into(&dir, &file_name(&meta, offset), &text));
            let mut s = lock(&this.0);
            match result {
                Ok(path) => {
                    s.status.last_export_path = Some(path.display().to_string());
                    s.status.last_export_error = None;
                }
                Err(f) => {
                    eprintln!("timewent: auto export: {}", f.detail);
                    s.status.last_export_error = Some(f);
                }
            }
        };
        if wait {
            job();
        } else if let Err(e) = std::thread::Builder::new()
            .name("timewent-export".into())
            .spawn(job)
        {
            lock(&self.0).status.last_export_error = Some(Failure::new(
                Code::Unknown,
                format!("could not start export: {e}"),
            ));
        }
    }
}

/// `timewent-YYYY-MM-DD-HHMM-s{id}.json`, local start time.
pub fn file_name(meta: &SessionMeta, offset_s: i32) -> String {
    let date = local_date(meta.started_at_ms, offset_s);
    let time: String = local_time(meta.started_at_ms, offset_s)
        .chars()
        .filter(char::is_ascii_digit)
        .take(4)
        .collect();
    format!("timewent-{date}-{time}-s{}.json", meta.id)
}

/// `~` and `~/…` expand to the home folder; anything else is taken as is.
pub fn expand_home(raw: &str, home: Option<&Path>) -> PathBuf {
    match (raw.strip_prefix('~'), home) {
        (Some(""), Some(h)) => h.to_path_buf(),
        (Some(rest), Some(h)) if rest.starts_with('/') => h.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(raw),
    }
}

/// The folder as a usable absolute path, created if missing.
pub fn prepare_dir(raw: &str) -> std::result::Result<PathBuf, Failure> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dir = expand_home(raw.trim(), home.as_deref());
    if !dir.is_absolute() {
        return Err(Failure::new(
            Code::Folder,
            format!("not an absolute folder: {raw}"),
        ));
    }
    fs::create_dir_all(&dir).map_err(|e| {
        Failure::new(
            Code::Folder,
            format!("could not create {}: {e}", dir.display()),
        )
    })?;
    if !dir.is_dir() {
        return Err(Failure::new(
            Code::Folder,
            format!("not a folder: {}", dir.display()),
        ));
    }
    Ok(dir)
}

fn write_into(dir: &Path, name: &str, text: &str) -> std::result::Result<PathBuf, Failure> {
    let dir = prepare_dir(&dir.to_string_lossy())?;
    let path = dir.join(name);
    fs::write(&path, text).map_err(|e| {
        let code = if e.kind() == ErrorKind::PermissionDenied {
            Code::NotWritable
        } else {
            Code::Unknown
        };
        Failure::new(code, format!("could not write {}: {e}", path.display()))
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_use_the_local_start_and_the_session_id() {
        let meta = SessionMeta {
            id: 42,
            // 2026-10-06T08:05:30Z = 11:05 in Istanbul.
            started_at_ms: 1_791_273_930_000,
            ended_at_ms: None,
        };
        assert_eq!(
            file_name(&meta, 3 * 3600),
            "timewent-2026-10-06-1105-s42.json"
        );
        assert_eq!(file_name(&meta, 0), "timewent-2026-10-06-0805-s42.json");
    }

    #[test]
    fn a_tilde_is_the_home_folder() {
        let home = Path::new("/Users/me");
        assert_eq!(
            expand_home("~/Documents/timewent", Some(home)),
            PathBuf::from("/Users/me/Documents/timewent")
        );
        assert_eq!(expand_home("~", Some(home)), PathBuf::from("/Users/me"));
        assert_eq!(expand_home("/tmp/x", Some(home)), PathBuf::from("/tmp/x"));
        assert_eq!(
            expand_home("~other/x", Some(home)),
            PathBuf::from("~other/x"),
            "other users' homes are not guessed"
        );
        assert_eq!(expand_home("~/x", None), PathBuf::from("~/x"));
    }

    #[test]
    fn the_folder_is_created_when_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("a/b/timewent");
        let got = prepare_dir(&target.display().to_string()).expect("created");
        assert!(got.is_dir());
        let file = dir.path().join("file");
        fs::write(&file, "x").expect("write");
        let err = prepare_dir(&file.display().to_string()).expect_err("a file");
        assert_eq!(err.code, Code::Folder);
        assert_eq!(
            prepare_dir("relative/dir").expect_err("relative").code,
            Code::Folder
        );
    }

    #[test]
    fn an_unwritable_folder_is_reported_not_raised() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let ro = dir.path().join("ro");
        fs::create_dir(&ro).expect("mkdir");
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).expect("chmod");
        let err = write_into(&ro, "x.json", "{}").expect_err("read-only");
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).expect("chmod back");
        assert_eq!(err.code, Code::NotWritable, "{}", err.detail);
    }
}

/// What `[Show in Finder]` opens (DESIGN §11.5): the last saved file if it still exists, else the
/// auto-save folder. `None` when there is nothing to show. The ui names only *which*, never a path.
pub fn reveal_export_target(
    last_export_path: Option<&str>,
    dir: Option<&str>,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let last = last_export_path.map(PathBuf::from).filter(|p| exists(p));
    last.or_else(|| {
        dir.map(|d| expand_home(d.trim(), home))
            .filter(|p| p.is_absolute() && exists(p))
    })
}

#[cfg(test)]
mod reveal_tests {
    use super::*;

    #[test]
    fn shows_the_last_file_then_the_folder_then_nothing() {
        let home = Path::new("/Users/me");
        let all = |_: &Path| true;
        let none = |_: &Path| false;
        let only_dir = |p: &Path| p == Path::new("/Users/me/Documents/timewent");
        let last = Some("/Users/me/Documents/timewent/a.json");
        let dir = Some("~/Documents/timewent");
        assert_eq!(
            reveal_export_target(last, dir, Some(home), all),
            Some(PathBuf::from("/Users/me/Documents/timewent/a.json"))
        );
        assert_eq!(
            reveal_export_target(last, dir, Some(home), only_dir),
            Some(PathBuf::from("/Users/me/Documents/timewent"))
        );
        assert_eq!(reveal_export_target(last, dir, Some(home), none), None);
        assert_eq!(reveal_export_target(None, None, Some(home), all), None);
        assert_eq!(
            reveal_export_target(None, Some("relative"), Some(home), all),
            None
        );
    }
}
