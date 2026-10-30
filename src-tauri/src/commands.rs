//! IPC commands (DESIGN §11.10). Thin: each one delegates to [`Engine`](crate::engine::Engine).
//! Async so none of them runs on (and blocks) the main thread.

use std::path::Path;
use std::process::Command;

use tauri::{AppHandle, State};
use timewent_core::{Config, Range, SessionMeta};

use crate::dto::{Info, Status, View};
use crate::error::{Error, Result};
use crate::export::ExportStatus;
use crate::prefs::Prefs;
use crate::state::AppState;
use crate::update::CheckResult;

const ACCESSIBILITY_PANE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

#[tauri::command]
pub async fn start_session(app: AppHandle, state: State<'_, AppState>) -> Result<Status> {
    state.start(&app, true)
}

#[tauri::command]
pub async fn stop_session(app: AppHandle, state: State<'_, AppState>) -> Result<Status> {
    state.stop(&app)
}

#[tauri::command]
pub async fn get_status(state: State<'_, AppState>) -> Result<Status> {
    Ok(state.status())
}

#[tauri::command]
pub async fn get_view(range: Range, state: State<'_, AppState>) -> Result<View> {
    state.engine.view(range, state.lang())
}

#[tauri::command]
pub async fn list_sessions(limit: u32, state: State<'_, AppState>) -> Result<Vec<SessionMeta>> {
    state.engine.sessions(limit)
}

#[tauri::command]
pub async fn export_json(range: Range, path: String, state: State<'_, AppState>) -> Result<String> {
    let written = state.engine.export(range, Path::new(&path), state.lang())?;
    Ok(written.display().to_string())
}

/// Past sessions for the data tab (DESIGN §11.5), newest first.
#[tauri::command]
pub async fn sessions_overview(
    limit: u32,
    offset: u32,
    state: State<'_, AppState>,
) -> Result<Vec<crate::dto::SessionOverview>> {
    state.engine.sessions_overview(limit, offset)
}

/// Deletes a past session and its raw samples permanently (never the open one).
#[tauri::command]
pub async fn delete_session(id: i64, state: State<'_, AppState>) -> Result<()> {
    state.engine.delete_session(id)
}

/// Apps and sites used in the last 30 days, for the activity editor (DESIGN §7.3).
#[tauri::command]
pub async fn seen_sources(state: State<'_, AppState>) -> Result<timewent_core::SeenSources> {
    state.engine.seen_sources()
}

/// Copies the export document to the macOS pasteboard natively (DESIGN §11.10): the webview's
/// clipboard API refuses writes that follow an awaited command (no user activation).
#[tauri::command]
pub async fn copy_json(range: Range, app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    let text = state.export_text(range)?;
    crate::window::copy_to_pasteboard(&app, text)
}

/// The same document `export_json` writes, as a string — for "copy as json".
#[tauri::command]
pub async fn export_json_string(range: Range, state: State<'_, AppState>) -> Result<String> {
    state.export_text(range)
}

#[tauri::command]
pub async fn get_config(state: State<'_, AppState>) -> Result<Config> {
    Ok(state.engine.config())
}

#[tauri::command]
pub async fn set_config(config: Config, state: State<'_, AppState>) -> Result<Config> {
    state.engine.set_config(config)
}

#[tauri::command]
pub async fn get_info(app: AppHandle, state: State<'_, AppState>) -> Result<Info> {
    Ok(Info {
        data_path: state.db_path.display().to_string(),
        version: app.package_info().version.to_string(),
    })
}

#[tauri::command]
pub async fn get_prefs(state: State<'_, AppState>) -> Result<Prefs> {
    Ok(state.prefs())
}

#[tauri::command]
pub async fn set_prefs(prefs: Prefs, app: AppHandle, state: State<'_, AppState>) -> Result<Prefs> {
    state.set_prefs(&app, prefs)
}

/// `esc` while peeking: puts the window back as it was (no-op when not peeking).
#[tauri::command]
pub async fn end_peek(app: AppHandle) {
    crate::window::peek(&app, crate::peek::Event::Esc);
}

/// Hides the window; tracking continues and the tray's "show window" brings it back.
/// During a peek this also ends it and hands the keyboard back.
#[tauri::command]
pub async fn hide_window(app: AppHandle) -> Result<()> {
    crate::window::hide(&app)?;
    crate::window::peek(&app, crate::peek::Event::WindowHidden);
    Ok(())
}

/// Resizes the window keeping its top-left corner where it is (no drift across peeks).
#[tauri::command]
pub async fn resize_window(width: f64, height: f64, app: AppHandle) -> Result<()> {
    crate::window::resize_keep_top(&app, width, height)?;
    Ok(())
}

/// The ui reports every expand / collapse, so peek restores exactly what was showing.
#[tauri::command]
pub async fn set_layout(layout: crate::peek::Layout, state: State<'_, AppState>) -> Result<()> {
    *crate::shared::lock(&state.layout) = layout;
    Ok(())
}

/// Same path as the tray's quit: `RunEvent::Exit` ends an open session, then the process
/// exits. (Accessory apps have no app menu, so ⌘Q reaches the app only through the ui.)
#[tauri::command]
pub async fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub async fn open_accessibility_settings() -> Result<()> {
    let status = Command::new("/usr/bin/open")
        .arg(ACCESSIBILITY_PANE)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Io(std::io::Error::other(format!(
            "open {ACCESSIBILITY_PANE} failed: {status}"
        ))))
    }
}

/// `[Show in Finder]` (DESIGN §11.5): `"data"` selects the database file; `"export"` the last
/// auto-saved file, or the auto-save folder. The ui never passes a path.
#[tauri::command]
pub async fn reveal(which: String, state: State<'_, AppState>) -> Result<()> {
    let target = match which.as_str() {
        "data" => Some(state.db_path.clone()),
        "export" => {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
            let last = state.engine.export_status().last_export_path;
            crate::export::reveal_export_target(
                last.as_deref(),
                state.prefs().auto_export_dir.as_deref(),
                home.as_deref(),
                |p| p.exists(),
            )
        }
        _ => None,
    };
    let Some(target) = target else {
        return Err(Error::Io(std::io::Error::other(format!(
            "nothing to show for {which}"
        ))));
    };
    let mut open = Command::new("/usr/bin/open");
    if target.is_file() {
        open.arg("-R"); // select the file in its folder
    }
    let status = open.arg(&target).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Io(std::io::Error::other(format!(
            "open {} failed: {status}",
            target.display()
        ))))
    }
}

/// The last auto-export: where it went, or why it failed (DESIGN §11.5).
#[tauri::command]
pub async fn export_status(state: State<'_, AppState>) -> Result<ExportStatus> {
    Ok(state.engine.export_status())
}

/// Native folder picker for the auto-save folder; `None` when cancelled.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().blocking_pick_folder();
    Ok(picked
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string()))
}

/// Asks GitHub for the latest release (DESIGN §11.6): network only on this call and the
/// automatic check. Never rejects: a failure is in `error`.
#[tauri::command]
pub async fn check_update(app: AppHandle, state: State<'_, AppState>) -> Result<CheckResult> {
    let current = app.package_info().version.to_string();
    let result = tauri::async_runtime::spawn_blocking(move || crate::update::check(&current))
        .await
        .map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
    state.note_update_check();
    Ok(result)
}

/// Downloads, verifies and installs the latest release, then relaunches. Rejects with the
/// JSON of `{ code, detail }`.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<()> {
    let current = app.package_info().version.to_string();
    let exe = std::env::current_exe()?;
    let engine_stop = {
        let app = app.clone();
        move || {
            use tauri::Manager;
            if let Some(state) = app.try_state::<AppState>() {
                state.save_window_pos(&app);
                if let Err(e) = state.engine.stop_with(true) {
                    eprintln!("timewent: could not end session before update: {e}");
                }
            }
        }
    };
    let installed = tauri::async_runtime::spawn_blocking(move || {
        crate::update::install(&current, &exe, engine_stop)
    })
    .await
    .map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?
    .map_err(Error::Coded)?;
    eprintln!("timewent: updated {}; relaunching", installed.display());
    app.exit(0);
    Ok(())
}

/// Opens a timewent page (release notes) in the browser. Only this repository's https pages.
#[tauri::command]
pub async fn open_url(url: String) -> Result<()> {
    if !is_repo_url(&url) {
        return Err(Error::InvalidPrefs(format!("refusing to open {url}")));
    }
    let status = Command::new("/usr/bin/open").arg(&url).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Io(std::io::Error::other(format!(
            "open {url} failed: {status}"
        ))))
    }
}

fn is_repo_url(url: &str) -> bool {
    url.starts_with(crate::update::REPO_URL_PREFIX)
        && !url.contains("..")
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::is_repo_url;

    #[test]
    fn only_this_repositorys_https_pages_open() {
        assert!(is_repo_url(
            "https://github.com/GDenizKaratas/timewent/releases/tag/v0.1.2"
        ));
        for bad in [
            "http://github.com/GDenizKaratas/timewent/releases",
            "https://github.com/GDenizKaratas/timewentx",
            "https://github.com/GDenizKaratas/timewent",
            "https://github.com/GDenizKaratas/timewent/../../evil",
            "https://evil.example/https://github.com/GDenizKaratas/timewent/",
            "file:///etc/passwd",
            "https://github.com/GDenizKaratas/timewent/ x",
            "-a Calculator",
        ] {
            assert!(!is_repo_url(bad), "{bad}");
        }
    }
}
