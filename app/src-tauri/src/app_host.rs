//! `Host`의 Tauri 구현. 이벤트, 메인 창, 메뉴바 표시, 재생 범위를 맡는다.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;
use tauri::image::Image;
use tauri::menu::MenuItem;
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::awake::KeepAwake;
use crate::host::Host;
use crate::queue::locked;

pub const MAIN_WINDOW: &str = "main";

pub struct TrayControls {
    pub tray: TrayIcon,
    pub toggle: MenuItem<Wry>,
    pub idle_icon: Image<'static>,
    pub recording_icon: Image<'static>,
}

pub struct TauriHost {
    app: AppHandle,
    tray: OnceLock<TrayControls>,
    awake: Mutex<Option<KeepAwake>>,
    /// 범위에서 뺀 저장 위치. 한번 뺀 경로는 Tauri 범위에서 다시 허용할 수 없다.
    forbidden: Mutex<HashSet<PathBuf>>,
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

impl TauriHost {
    pub fn new(app: AppHandle) -> TauriHost {
        TauriHost { app, tray: OnceLock::new(), awake: Mutex::new(None), forbidden: Mutex::new(HashSet::new()) }
    }

    pub fn set_tray(&self, controls: TrayControls) {
        let _ = self.tray.set(controls);
    }
}

fn roots_of(path: &Path) -> Vec<PathBuf> {
    let mut v = vec![path.to_path_buf()];
    if let Ok(c) = path.canonicalize() {
        if c != path {
            v.push(c);
        }
    }
    v
}

impl Host for TauriHost {
    fn emit(&self, event: &str, payload: Value) {
        if let Err(e) = self.app.emit(event, payload) {
            eprintln!("이벤트를 보내지 못했습니다({event}): {e}");
        }
    }

    fn show_main_window(&self) {
        show_main_window(&self.app);
    }

    fn recording_changed(&self, recording: bool) {
        *locked(&self.awake) = recording.then(KeepAwake::start);
        let Some(t) = self.tray.get() else { return };
        let _ = t.toggle.set_text(if recording { "녹음 종료" } else { "녹음 시작" });
        let _ = if recording {
            t.tray.set_icon(Some(t.recording_icon.clone()))
        } else {
            t.tray.set_icon_templated(Some(t.idle_icon.clone()))
        };
        let _ = t.tray.set_title(recording.then_some("녹음 중"));
        let _ = t.tray.set_tooltip(Some(if recording { "Kiroku: 녹음 중" } else { "Kiroku" }));
    }

    fn storage_root_changed(&self, old: Option<&Path>, new: &Path) {
        let scope = self.app.asset_protocol_scope();
        if let Some(old) = old {
            for p in roots_of(old) {
                if scope.forbid_directory(&p, true).is_ok() {
                    locked(&self.forbidden).insert(p);
                }
            }
        }
        if roots_of(new).iter().any(|p| locked(&self.forbidden).contains(p)) {
            eprintln!("이전에 쓰던 저장 위치로 되돌렸습니다. 재생 범위는 앱을 다시 시작해야 열립니다.");
        }
        for p in roots_of(new) {
            if let Err(e) = scope.allow_directory(&p, true) {
                eprintln!("재생 범위를 열지 못했습니다({}): {e}", p.display());
            }
        }
    }
}
