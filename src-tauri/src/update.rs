//! Updates from inside the app (DESIGN §11.6). The only network timewent ever does, and only
//! when asked (the button) or allowed (the automatic check): one GET of the latest release, and on
//! install one download of its zip. HTTPS through the system `curl`, so no TLS stack is
//! compiled in. The rest — version compare, release parsing, bundle checks, the in-place
//! swap — is plain code tested on temp folders.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::error::{Code, Failure};

pub const LATEST_URL: &str = "https://api.github.com/repos/GDenizKaratas/timewent/releases/latest";
/// Everything timewent opens or downloads lives under this prefix.
pub const REPO_URL_PREFIX: &str = "https://github.com/GDenizKaratas/timewent/";
pub const ASSET_NAME: &str = "timewent-macos-universal.zip";
pub const BUNDLE_ID: &str = "dev.timewent.app";
/// How often the automatic check runs (besides once at launch).
pub const DAY_MS: i64 = 86_400_000;

/// What `check_update` returns (DESIGN §11.10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckResult {
    pub current: String,
    pub latest: Option<String>,
    pub newer: bool,
    pub notes_url: Option<String>,
    pub error: Option<Failure>,
}

/// `MAJOR.MINOR.PATCH`, compared numerically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// `1.2.3` or `v1.2.3`. Pre-releases and anything else are not versions to update to.
pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim();
    let s = s.strip_prefix('v').unwrap_or(s);
    let mut parts = s.split('.');
    let mut next = || -> Option<u64> {
        let p = parts.next()?;
        (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && p.len() <= 9)
            .then(|| p.parse().ok())
            .flatten()
    };
    let v = Version(next()?, next()?, next()?);
    parts.next().is_none().then_some(v)
}

/// The latest release, as far as an update needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The release page (`What's new`), only if it is this repository's.
    pub notes_url: Option<String>,
    /// The universal zip, only if it is this repository's download.
    pub asset_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

fn ours(url: &str) -> bool {
    url.starts_with(REPO_URL_PREFIX) && !url.contains("..")
}

/// GitHub's `releases/latest` JSON → [`Release`].
pub fn parse_release(json: &str) -> Result<Release, Failure> {
    let r: ApiRelease = serde_json::from_str(json)
        .map_err(|e| Failure::new(Code::Network, format!("unexpected answer from GitHub: {e}")))?;
    let version = parse_version(&r.tag_name).ok_or_else(|| {
        Failure::new(
            Code::Unknown,
            format!("latest release tag is not a version: {}", r.tag_name),
        )
    })?;
    Ok(Release {
        version,
        notes_url: r.html_url.filter(|u| ours(u)),
        asset_url: r
            .assets
            .into_iter()
            .find(|a| a.name == ASSET_NAME)
            .map(|a| a.browser_download_url)
            .filter(|u| ours(u)),
    })
}

/// The answer for the ui from the current version and what fetching the latest gave.
pub fn check_result(current: &str, latest: Result<Release, Failure>) -> CheckResult {
    let cur = parse_version(current);
    match latest {
        Ok(r) => CheckResult {
            current: current.to_string(),
            latest: Some(r.version.to_string()),
            newer: cur.is_some_and(|c| r.version > c),
            notes_url: r.notes_url,
            error: None,
        },
        Err(e) => CheckResult {
            current: current.to_string(),
            latest: None,
            newer: false,
            notes_url: None,
            error: Some(e),
        },
    }
}

/// `curl` restricted to HTTPS, redirects included; failures are `network`.
fn curl(args: &[&str]) -> Result<Vec<u8>, Failure> {
    let out = Command::new("/usr/bin/curl")
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "120",
            "--connect-timeout",
            "15",
            "--user-agent",
            "timewent-update-check",
        ])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Failure::new(Code::Network, format!("curl: {e}")))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(Failure::new(
            Code::Network,
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ))
    }
}

pub fn fetch_latest() -> Result<Release, Failure> {
    let body = curl(&[
        "--header",
        "Accept: application/vnd.github+json",
        LATEST_URL,
    ])?;
    parse_release(&String::from_utf8_lossy(&body))
}

pub fn check(current: &str) -> CheckResult {
    check_result(current, fetch_latest())
}

/// The `.app` folder an executable runs from (`…/timewent.app/Contents/MacOS/timewent`).
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension().is_some_and(|e| e == "app"))
    .then(|| app.to_path_buf())
}

fn plist_value(app: &Path, key: &str) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The downloaded bundle is timewent and newer than what runs. Returns its version.
pub fn verify_identity(app: &Path, current: &str) -> Result<Version, Failure> {
    let bad = |d: String| Failure::new(Code::VerifyFailed, d);
    let id = plist_value(app, "CFBundleIdentifier")
        .ok_or_else(|| bad(format!("no bundle id in {}", app.display())))?;
    if id != BUNDLE_ID {
        return Err(bad(format!("bundle id is {id}, expected {BUNDLE_ID}")));
    }
    let raw = plist_value(app, "CFBundleShortVersionString")
        .ok_or_else(|| bad("no version in the downloaded app".into()))?;
    let version = parse_version(&raw).ok_or_else(|| bad(format!("bad version {raw}")))?;
    let cur =
        parse_version(current).ok_or_else(|| bad(format!("bad current version {current}")))?;
    if version <= cur {
        return Err(bad(format!("downloaded {version} is not newer than {cur}")));
    }
    Ok(version)
}

/// `codesign --verify --deep --strict`: the bundle is intact as signed.
pub fn verify_signature(app: &Path) -> Result<(), Failure> {
    let out = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()
        .map_err(|e| Failure::new(Code::VerifyFailed, format!("codesign: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Failure::new(
            Code::VerifyFailed,
            format!(
                "signature check failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ))
    }
}

fn io_failure(what: &str, path: &Path, e: &std::io::Error) -> Failure {
    let code = if e.kind() == ErrorKind::PermissionDenied || e.raw_os_error() == Some(30) {
        Code::NotWritable // EACCES / EPERM / EROFS
    } else {
        Code::Unknown
    };
    Failure::new(code, format!("{what} {}: {e}", path.display()))
}

/// The running bundle can be replaced: its folder takes new entries and it can be moved.
pub fn check_writable(target: &Path) -> Result<(), Failure> {
    let parent = target
        .parent()
        .ok_or_else(|| Failure::new(Code::NotWritable, "the app has no parent folder"))?;
    let probe = parent.join(".timewent-write-check");
    fs::write(&probe, b"")
        .and_then(|()| fs::remove_file(&probe))
        .map_err(|e| io_failure("cannot write to", parent, &e))?;
    let meta = fs::metadata(target).map_err(|e| io_failure("cannot read", target, &e))?;
    if meta.permissions().readonly() {
        return Err(Failure::new(
            Code::NotWritable,
            format!("{} is read-only", target.display()),
        ));
    }
    Ok(())
}

fn ditto(from: &Path, to: &Path, extra: &[&str]) -> Result<(), Failure> {
    let out = Command::new("/usr/bin/ditto")
        .args(extra)
        .arg(from)
        .arg(to)
        .output()
        .map_err(|e| Failure::new(Code::Unknown, format!("ditto: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let code = if err.contains("Permission denied") || err.contains("Read-only") {
            Code::NotWritable
        } else {
            Code::Unknown
        };
        Err(Failure::new(code, format!("ditto: {err}")))
    }
}

/// Replaces the bundle at `target` with `new` in place: the new one is copied next to it
/// first (same volume), then swapped in by two renames; if the second fails, the old one is
/// put back. Data and prefs live elsewhere and are untouched.
pub fn replace_bundle(target: &Path, new: &Path) -> Result<(), Failure> {
    let parent = target
        .parent()
        .ok_or_else(|| Failure::new(Code::NotWritable, "the app has no parent folder"))?;
    let staged = parent.join(".timewent-update.app");
    let backup = parent.join(".timewent-previous.app");
    for leftover in [&staged, &backup] {
        if leftover.exists() {
            fs::remove_dir_all(leftover).map_err(|e| io_failure("cannot remove", leftover, &e))?;
        }
    }
    ditto(new, &staged, &[])?;
    if let Err(e) = fs::rename(target, &backup) {
        let _ = fs::remove_dir_all(&staged);
        return Err(io_failure("cannot move", target, &e));
    }
    if let Err(e) = fs::rename(&staged, target) {
        // Put the running version back where it was.
        let _ = fs::rename(&backup, target);
        let _ = fs::remove_dir_all(&staged);
        return Err(io_failure("cannot install to", target, &e));
    }
    if let Err(e) = fs::remove_dir_all(&backup) {
        eprintln!("timewent: could not remove the previous version: {e}");
    }
    Ok(())
}

/// Clears the download flag so Gatekeeper does not block the relaunch (not notarized yet).
pub fn clear_quarantine(app: &Path) {
    let _ = Command::new("/usr/bin/xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(app)
        .status();
}

/// Opens `app` again once this process (`pid`) has exited.
pub fn relaunch_after_exit(app: &Path, pid: u32) -> Result<(), Failure> {
    Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; /usr/bin/open "$2""#)
        .arg("timewent-relaunch")
        .arg(pid.to_string())
        .arg(app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| Failure::new(Code::Unknown, format!("cannot relaunch: {e}")))
}

/// A fresh, private working folder under the system temp dir, removed on drop.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> Result<Self, Failure> {
        let base = std::env::temp_dir().join(format!(
            "timewent-update-{}-{}",
            std::process::id(),
            crate::clock::now_ms()
        ));
        fs::create_dir_all(&base).map_err(|e| io_failure("cannot create", &base, &e))?;
        Ok(Self(base))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Downloads, unpacks and checks the latest release. Returns the verified bundle (inside the
/// returned work folder, which must outlive its use).
fn download_verified(current: &str) -> Result<(WorkDir, PathBuf), Failure> {
    let release = fetch_latest()?;
    let cur = parse_version(current)
        .ok_or_else(|| Failure::new(Code::Unknown, format!("bad current version {current}")))?;
    if release.version <= cur {
        return Err(Failure::new(
            Code::Unknown,
            format!("{cur} is already the latest version"),
        ));
    }
    let url = release.asset_url.ok_or_else(|| {
        Failure::new(
            Code::NoAsset,
            format!("release {} has no {ASSET_NAME}", release.version),
        )
    })?;
    let work = WorkDir::new()?;
    let zip = work.0.join(ASSET_NAME);
    let zip_s = zip.to_string_lossy().into_owned();
    curl(&["--output", &zip_s, &url])?;
    let unpacked = work.0.join("unpacked");
    ditto(&zip, &unpacked, &["-x", "-k"])
        .map_err(|f| Failure::new(Code::VerifyFailed, f.detail))?;
    let app = unpacked.join("timewent.app");
    if !app.is_dir() {
        return Err(Failure::new(
            Code::VerifyFailed,
            "the download holds no timewent.app",
        ));
    }
    verify_identity(&app, current)?;
    verify_signature(&app)?;
    Ok((work, app))
}

/// The whole install (DESIGN §11.6): download and verify, check that the running bundle can
/// be replaced, `end_session` (clean stop), swap the bundle, clear quarantine and schedule the
/// relaunch. The caller then quits.
pub fn install(
    current: &str,
    running_exe: &Path,
    end_session: impl FnOnce(),
) -> Result<PathBuf, Failure> {
    let target = bundle_of(running_exe).ok_or_else(|| {
        Failure::new(
            Code::NotWritable,
            format!(
                "not running from an app bundle ({}); use install.sh",
                running_exe.display()
            ),
        )
    })?;
    check_writable(&target)?;
    let (_work, app) = download_verified(current)?;
    end_session();
    replace_bundle(&target, &app)?;
    clear_quarantine(&target);
    relaunch_after_exit(&target, std::process::id())?;
    Ok(target)
}

/// `{ "last_check_ms": … }` next to prefs: when the automatic check last ran.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct UpdateState {
    pub last_check_ms: i64,
}

/// The automatic check is due: the pref is on, and this is launch or a day has passed since the
/// last one.
pub fn check_due(enabled: bool, at_launch: bool, last_check_ms: i64, now_ms: i64) -> bool {
    enabled && (at_launch || now_ms - last_check_ms >= DAY_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_with_or_without_v_and_compare_numerically() {
        assert_eq!(parse_version("v0.1.2"), Some(Version(0, 1, 2)));
        assert_eq!(parse_version("1.10.0"), Some(Version(1, 10, 0)));
        assert!(Version(0, 10, 0) > Version(0, 9, 9));
        assert!(Version(1, 0, 0) > Version(0, 99, 99));
        for bad in [
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.3-beta",
            "v1..3",
            " 1.2.3 x",
        ] {
            assert_eq!(parse_version(bad), None, "{bad:?}");
        }
    }

    fn release_json(tag: &str, asset_url: &str) -> String {
        serde_json::json!({
            "tag_name": tag,
            "html_url": format!("https://github.com/GDenizKaratas/timewent/releases/tag/{tag}"),
            "assets": [
                {"name": "other.zip", "browser_download_url": "https://github.com/GDenizKaratas/timewent/releases/download/x/other.zip"},
                {"name": ASSET_NAME, "browser_download_url": asset_url}
            ]
        })
        .to_string()
    }

    #[test]
    fn a_release_gives_its_version_notes_and_universal_zip() {
        let url = "https://github.com/GDenizKaratas/timewent/releases/download/v0.1.2/timewent-macos-universal.zip";
        let r = parse_release(&release_json("v0.1.2", url)).expect("release");
        assert_eq!(r.version, Version(0, 1, 2));
        assert_eq!(r.asset_url.as_deref(), Some(url));
        assert_eq!(
            r.notes_url.as_deref(),
            Some("https://github.com/GDenizKaratas/timewent/releases/tag/v0.1.2")
        );
    }

    #[test]
    fn urls_outside_the_repository_are_dropped() {
        let r = parse_release(&release_json("v0.1.2", "https://evil.example/timewent.zip"))
            .expect("release");
        assert_eq!(r.asset_url, None);
        let r = parse_release(&release_json(
            "v0.1.2",
            "http://github.com/GDenizKaratas/timewent/releases/download/v0.1.2/x.zip",
        ))
        .expect("release");
        assert_eq!(r.asset_url, None, "plain http");
        assert_eq!(
            parse_release("{nope").expect_err("garbage").code,
            Code::Network
        );
        assert_eq!(
            parse_release(r#"{"tag_name":"nightly"}"#)
                .expect_err("not a version")
                .code,
            Code::Unknown
        );
    }

    #[test]
    fn the_check_says_newer_only_for_a_higher_version() {
        let rel = |v| Release {
            version: v,
            notes_url: Some("https://github.com/GDenizKaratas/timewent/releases/tag/v0.1.2".into()),
            asset_url: None,
        };
        let r = check_result("0.1.0", Ok(rel(Version(0, 1, 2))));
        assert_eq!(
            serde_json::to_value(&r).expect("json"),
            serde_json::json!({
                "current": "0.1.0", "latest": "0.1.2", "newer": true,
                "notes_url": "https://github.com/GDenizKaratas/timewent/releases/tag/v0.1.2",
                "error": null
            })
        );
        assert!(!check_result("0.1.2", Ok(rel(Version(0, 1, 2)))).newer);
        assert!(!check_result("0.2.0", Ok(rel(Version(0, 1, 2)))).newer);
        let offline = check_result("0.1.0", Err(Failure::new(Code::Network, "no route")));
        assert_eq!(
            serde_json::to_value(&offline).expect("json")["error"],
            serde_json::json!({"code": "network", "detail": "no route"})
        );
        assert!(!offline.newer && offline.latest.is_none());
    }

    #[test]
    fn the_bundle_is_found_from_its_executable() {
        assert_eq!(
            bundle_of(Path::new(
                "/Applications/timewent.app/Contents/MacOS/timewent"
            )),
            Some(PathBuf::from("/Applications/timewent.app"))
        );
        assert_eq!(
            bundle_of(Path::new("/Users/me/target/debug/timewent")),
            None
        );
    }

    /// A minimal bundle: Info.plist plus a payload file to tell versions apart.
    fn fake_app(dir: &Path, name: &str, id: &str, version: &str, payload: &str) -> PathBuf {
        let app = dir.join(name);
        fs::create_dir_all(app.join("Contents/MacOS")).expect("mkdir");
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
            ),
        )
        .expect("plist");
        fs::write(app.join("Contents/MacOS/timewent"), payload).expect("payload");
        app
    }

    #[test]
    fn identity_checks_bundle_id_and_a_newer_version() {
        let dir = tempfile::tempdir().expect("tempdir");
        let good = fake_app(dir.path(), "a.app", BUNDLE_ID, "0.1.2", "new");
        assert_eq!(verify_identity(&good, "0.1.0"), Ok(Version(0, 1, 2)));
        let same = verify_identity(&good, "0.1.2").expect_err("not newer");
        assert_eq!(same.code, Code::VerifyFailed);
        let other = fake_app(dir.path(), "b.app", "com.evil.app", "9.9.9", "x");
        let err = verify_identity(&other, "0.1.0").expect_err("wrong id");
        assert!(err.detail.contains("com.evil.app"), "{}", err.detail);
        let empty = dir.path().join("c.app");
        fs::create_dir_all(&empty).expect("mkdir");
        assert_eq!(
            verify_identity(&empty, "0.1.0").expect_err("no plist").code,
            Code::VerifyFailed
        );
    }

    #[test]
    fn an_unsigned_bundle_fails_the_signature_check() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app = fake_app(dir.path(), "timewent.app", BUNDLE_ID, "0.1.2", "new");
        assert_eq!(
            verify_signature(&app).expect_err("unsigned").code,
            Code::VerifyFailed
        );
    }

    #[test]
    fn replacing_swaps_the_bundle_in_place_and_leaves_no_leftovers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let apps = dir.path().join("Applications");
        fs::create_dir(&apps).expect("mkdir");
        let running = fake_app(&apps, "timewent.app", BUNDLE_ID, "0.1.0", "old");
        let downloads = dir.path().join("dl");
        let new = fake_app(&downloads, "timewent.app", BUNDLE_ID, "0.1.2", "new");
        replace_bundle(&running, &new).expect("replace");
        assert_eq!(
            fs::read_to_string(running.join("Contents/MacOS/timewent")).expect("read"),
            "new"
        );
        assert_eq!(
            plist_value(&running, "CFBundleShortVersionString").as_deref(),
            Some("0.1.2")
        );
        let mut left: Vec<String> = fs::read_dir(&apps)
            .expect("ls")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["timewent.app"]);
    }

    #[test]
    fn a_read_only_folder_is_reported_before_anything_changes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let apps = dir.path().join("Applications");
        fs::create_dir(&apps).expect("mkdir");
        let running = fake_app(&apps, "timewent.app", BUNDLE_ID, "0.1.0", "old");
        let new = fake_app(
            &dir.path().join("dl"),
            "timewent.app",
            BUNDLE_ID,
            "0.1.2",
            "new",
        );
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o555)).expect("chmod");
        let check = check_writable(&running);
        let replace = replace_bundle(&running, &new);
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o755)).expect("chmod back");
        assert_eq!(check.expect_err("read-only").code, Code::NotWritable);
        assert_eq!(replace.expect_err("read-only").code, Code::NotWritable);
        assert_eq!(
            fs::read_to_string(running.join("Contents/MacOS/timewent")).expect("read"),
            "old",
            "the running version is untouched"
        );
    }

    #[test]
    fn leftovers_from_an_interrupted_update_are_cleared() {
        let dir = tempfile::tempdir().expect("tempdir");
        let running = fake_app(dir.path(), "timewent.app", BUNDLE_ID, "0.1.0", "old");
        fake_app(
            dir.path(),
            ".timewent-update.app",
            BUNDLE_ID,
            "0.0.1",
            "junk",
        );
        fake_app(
            dir.path(),
            ".timewent-previous.app",
            BUNDLE_ID,
            "0.0.1",
            "junk",
        );
        let new = fake_app(
            &dir.path().join("dl"),
            "timewent.app",
            BUNDLE_ID,
            "0.1.2",
            "new",
        );
        replace_bundle(&running, &new).expect("replace");
        assert!(!dir.path().join(".timewent-update.app").exists());
        assert!(!dir.path().join(".timewent-previous.app").exists());
    }

    #[test]
    fn the_automatic_check_runs_at_launch_and_daily_only_when_on() {
        let now = 1_800_000_000_000;
        assert!(!check_due(false, true, 0, now), "turned off: never");
        assert!(check_due(true, true, now - 1, now), "every launch");
        assert!(check_due(true, false, 0, now), "never checked");
        assert!(!check_due(true, false, now - DAY_MS + 1, now));
        assert!(check_due(true, false, now - DAY_MS, now));
    }
}
