//! kiroku 데스크톱 앱의 뒤쪽. `service`가 일을 하고 나머지는 Tauri에 잇는 껍데기다.

pub mod app_host;
pub mod awake;
pub mod commands;
pub mod error;
pub mod host;
pub mod input;
pub mod platform;
pub mod queue;
pub mod recorder;
pub mod service;
pub mod tray;
pub mod wire;

use std::sync::Arc;

use kiroku_core::connector::RunOptions;
use kiroku_core::paths::Paths;
use tauri::{Manager, RunEvent, WindowEvent};

use crate::app_host::{show_main_window, TauriHost, MAIN_WINDOW};
use crate::input::{CpalBackend, InputBackend};
use crate::service::Service;

/// 개발용 확인: 환경 변수 `KIROKU_DEBUG_INPUT_WAV`가 있으면 마이크 대신 그 WAV를 녹음 소스로 쓴다. 디버그 빌드에서만 동작한다.
fn input_backend() -> Arc<dyn InputBackend> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("KIROKU_DEBUG_INPUT_WAV") {
        match input::SamplesBackend::from_wav(std::path::Path::new(&path), input::Pace::Looped { speed: 1.0 }) {
            Ok(b) => return Arc::new(b),
            Err(e) => eprintln!("디버그 입력을 쓰지 못해 마이크를 씁니다: {e}"),
        }
    }
    Arc::new(CpalBackend)
}

/// 화면이 부르는 명령 전부를 등록한다. 시험이 모의 런타임에서도 같은 등록을 쓴다.
pub fn register<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::get_settings,
        commands::update_settings,
        commands::list_input_devices,
        commands::get_recording_state,
        commands::get_mic_permission,
        commands::request_mic_permission,
        commands::open_mic_settings,
        commands::start_recording,
        commands::set_recording_language,
        commands::stop_recording,
        commands::list_projects,
        commands::create_project,
        commands::list_meetings,
        commands::get_meeting,
        commands::get_waveform,
        commands::set_meeting_info,
        commands::retry_processing,
        commands::edit_utterance_text,
        commands::edit_utterance_speaker,
        commands::rename_speaker,
        commands::split_utterance,
        commands::set_reviewed,
        commands::list_people,
        commands::get_terms,
        commands::set_terms,
        commands::export_text,
        commands::copy_export,
        commands::save_export,
        commands::reveal_meeting,
        commands::delete_audio,
        commands::delete_meeting,
        commands::check_connectors,
        commands::install_connector_items,
        commands::reveal_connectors_folder,
    ])
}

pub fn run() {
    let app = register(tauri::Builder::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main_window(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let host = Arc::new(TauriHost::new(handle.clone()));
            let service = Service::new(Paths::from_env(), RunOptions::default(), host.clone(), input_backend())
                .map_err(|e| e.to_string())?;
            tray::build(&handle, &host)?;
            app.manage(Arc::clone(&service));
            let report_service = Arc::clone(&service);
            std::thread::spawn(move || {
                let report = report_service.startup();
                for e in &report.errors {
                    eprintln!("시작 중 문제: {e}");
                }
                eprintln!("시작: 끊긴 녹음 {}건 복구, 처리 대기 {}건", report.recovered, report.queued);
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN_WINDOW {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("Tauri 앱을 만들지 못했습니다");

    app.run(|handle, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main_window(handle),
        RunEvent::ExitRequested { api, code, .. } => match code {
            None => api.prevent_exit(),
            Some(_) => {
                if let Some(service) = handle.try_state::<Arc<Service>>() {
                    service.shutdown();
                }
            }
        },
        _ => {}
    });
}
