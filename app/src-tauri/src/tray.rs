//! 메뉴바(트레이): 녹음 시작과 종료, 창 열기, 종료.

use std::sync::Arc;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::app_host::{show_main_window, TauriHost, TrayControls};
use crate::service::Service;

const ID_TOGGLE: &str = "toggle";
const ID_OPEN: &str = "open";
const ID_QUIT: &str = "quit";

pub fn toggle_recording(app: &AppHandle) {
    let service = Arc::clone(&app.state::<Arc<Service>>());
    let app = app.clone();
    std::thread::spawn(move || {
        let result = if service.get_recording_state().is_some() {
            service.stop_recording().map(|_| ())
        } else {
            service.start_recording().map(|_| ())
        };
        if let Err(e) = result {
            show_main_window(&app);
            if e.code == "mic_permission" {
                if let Err(err) = app.emit("mic-permission-needed", serde_json::Value::Null) {
                    eprintln!("이벤트를 보내지 못했습니다(mic-permission-needed): {err}");
                }
                return;
            }
            app.dialog().message(e.message).title("Kiroku").kind(MessageDialogKind::Error).show(|_| {});
        }
    });
}

pub fn quit(app: &AppHandle) {
    let service = Arc::clone(&app.state::<Arc<Service>>());
    let app = app.clone();
    std::thread::spawn(move || {
        service.shutdown();
        app.exit(0);
    });
}

pub fn build(app: &AppHandle, host: &TauriHost) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, ID_TOGGLE, "녹음 시작", true, None::<&str>)?;
    let open = MenuItem::with_id(app, ID_OPEN, "창 열기", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, ID_QUIT, "종료", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&toggle, &open, &separator, &quit_item])?;
    let idle_icon = Image::from_bytes(include_bytes!("../icons/tray.png"))?;
    let recording_icon = Image::from_bytes(include_bytes!("../icons/tray-recording.png"))?;
    let tray = TrayIconBuilder::with_id("main")
        .icon_templated(idle_icon.clone())
        .tooltip("Kiroku")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            ID_TOGGLE => toggle_recording(app),
            ID_OPEN => show_main_window(app),
            ID_QUIT => quit(app),
            _ => {}
        })
        .build(app)?;
    host.set_tray(TrayControls { tray, toggle, idle_icon, recording_icon });
    Ok(())
}
