//! Tauri 명령. 실제 일은 `Service`가 하고 여기서는 인자를 넘기고 결과를 돌려줄 뿐이다.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;

use crate::app_host::MAIN_WINDOW;
use crate::error::{CommandError, CommandResult};
use crate::platform::MicPermission;
use crate::service::Service;
use crate::wire::{self, SettingsPatch};

type Svc<'a> = State<'a, Arc<Service>>;

async fn run<T, F>(state: &Svc<'_>, f: F) -> CommandResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Service) -> CommandResult<T> + Send + 'static,
{
    let service = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || f(&service))
        .await
        .map_err(|e| CommandError::new("internal", format!("내부 오류가 발생했습니다: {e}")))?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_settings(state: Svc<'_>) -> CommandResult<wire::Settings> {
    run(&state, |s| Ok(s.get_settings())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_settings(state: Svc<'_>, patch: SettingsPatch) -> CommandResult<wire::Settings> {
    run(&state, move |s| s.update_settings(patch)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_input_devices(state: Svc<'_>) -> CommandResult<Vec<wire::InputDevice>> {
    run(&state, |s| s.list_input_devices()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_recording_state(state: Svc<'_>) -> CommandResult<Option<wire::RecordingState>> {
    run(&state, |s| Ok(s.get_recording_state())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_mic_permission(state: Svc<'_>) -> CommandResult<MicPermission> {
    run(&state, |s| Ok(s.get_mic_permission())).await
}

/// 운영체제의 권한 창이 떠 있는 동안 기다리므로 블로킹 스레드에서 돈다.
#[tauri::command(rename_all = "snake_case")]
pub async fn request_mic_permission(state: Svc<'_>) -> CommandResult<MicPermission> {
    run(&state, |s| Ok(s.request_mic_permission())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn open_mic_settings() -> CommandResult<()> {
    crate::platform::open_mic_settings()
        .map_err(|e| CommandError::new("io", format!("시스템 설정을 열지 못했습니다: {e}")))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_recording_language(state: Svc<'_>, language: String) -> CommandResult<wire::RecordingState> {
    run(&state, move |s| s.set_recording_language(&language)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reveal_connectors_folder(state: Svc<'_>) -> CommandResult<()> {
    run(&state, |s| {
        let dir = s.connectors_folder()?;
        crate::platform::open_folder(&dir)
            .map_err(|e| CommandError::new("io", format!("폴더를 열지 못했습니다({}): {e}", dir.display())))
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn start_recording(state: Svc<'_>) -> CommandResult<wire::RecordingState> {
    run(&state, |s| s.start_recording()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn stop_recording(state: Svc<'_>) -> CommandResult<wire::MeetingSummary> {
    run(&state, |s| s.stop_recording()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_projects(state: Svc<'_>) -> CommandResult<Vec<wire::Project>> {
    run(&state, |s| s.list_projects()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_project(state: Svc<'_>, name: String) -> CommandResult<wire::Project> {
    run(&state, move |s| s.create_project(&name)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_meetings(
    state: Svc<'_>,
    project: Option<String>,
    from: Option<String>,
    to: Option<String>,
) -> CommandResult<Vec<wire::MeetingSummary>> {
    run(&state, move |s| s.list_meetings(project.as_deref(), from.as_deref(), to.as_deref())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_meeting(state: Svc<'_>, meeting_id: String) -> CommandResult<wire::MeetingDetail> {
    run(&state, move |s| s.get_meeting(&meeting_id)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_waveform(state: Svc<'_>, meeting_id: String, track: String) -> CommandResult<Option<wire::Waveform>> {
    run(&state, move |s| s.get_waveform(&meeting_id, &track)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_meeting_info(
    state: Svc<'_>,
    meeting_id: String,
    title: Option<String>,
    project: Option<String>,
) -> CommandResult<wire::MeetingSummary> {
    run(&state, move |s| s.set_meeting_info(&meeting_id, title.as_deref(), project.as_deref())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn retry_processing(
    state: Svc<'_>,
    meeting_id: String,
    from_step: Option<String>,
) -> CommandResult<wire::MeetingSummary> {
    run(&state, move |s| s.retry_processing(&meeting_id, from_step.as_deref())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn edit_utterance_text(
    state: Svc<'_>,
    meeting_id: String,
    utterance_id: String,
    text: String,
) -> CommandResult<wire::Transcript> {
    run(&state, move |s| s.edit_utterance_text(&meeting_id, &utterance_id, &text)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn edit_utterance_speaker(
    state: Svc<'_>,
    meeting_id: String,
    utterance_id: String,
    speaker_id: Option<String>,
    new_speaker_name: Option<String>,
) -> CommandResult<wire::Transcript> {
    run(&state, move |s| {
        s.edit_utterance_speaker(&meeting_id, &utterance_id, speaker_id.as_deref(), new_speaker_name.as_deref())
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn rename_speaker(
    state: Svc<'_>,
    meeting_id: String,
    speaker_id: String,
    name: String,
) -> CommandResult<wire::Transcript> {
    run(&state, move |s| s.rename_speaker(&meeting_id, &speaker_id, &name)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn split_utterance(
    state: Svc<'_>,
    meeting_id: String,
    utterance_id: String,
    at_char: usize,
) -> CommandResult<wire::Transcript> {
    run(&state, move |s| s.split_utterance(&meeting_id, &utterance_id, at_char)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_reviewed(state: Svc<'_>, meeting_id: String, value: bool) -> CommandResult<wire::MeetingSummary> {
    run(&state, move |s| s.set_reviewed(&meeting_id, value)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_people(state: Svc<'_>) -> CommandResult<Vec<wire::Person>> {
    run(&state, |s| Ok(s.list_people())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_terms(state: Svc<'_>, project: Option<String>) -> CommandResult<Vec<String>> {
    run(&state, move |s| Ok(s.get_terms(project.as_deref()))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_terms(state: Svc<'_>, project: Option<String>, terms: Vec<String>) -> CommandResult<Vec<String>> {
    run(&state, move |s| s.set_terms(project.as_deref(), &terms)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_text(state: Svc<'_>, meeting_id: String, format: String) -> CommandResult<String> {
    run(&state, move |s| s.export_text(&meeting_id, &format)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn copy_export<R: Runtime>(
    app: AppHandle<R>,
    state: Svc<'_>,
    meeting_id: String,
    format: String,
) -> CommandResult<()> {
    let text = run(&state, move |s| s.export_text(&meeting_id, &format)).await?;
    app.clipboard()
        .write_text(text)
        .map_err(|e| CommandError::new("clipboard", format!("클립보드에 복사하지 못했습니다: {e}")))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_export<R: Runtime>(
    app: AppHandle<R>,
    state: Svc<'_>,
    meeting_id: String,
    format: String,
) -> CommandResult<Option<String>> {
    let (id, fmt) = (meeting_id.clone(), format.clone());
    let name = run(&state, move |s| s.export_file_name(&id, &fmt)).await?;
    let extension = if format == "md" { "md" } else { "txt" };
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app.dialog().file().set_file_name(name).add_filter("회의록", &[extension]);
        if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
            dialog = dialog.set_parent(&w);
        }
        dialog.blocking_save_file()
    })
    .await
    .map_err(|e| CommandError::new("internal", format!("저장 대화상자를 열지 못했습니다: {e}")))?;
    let Some(picked) = picked else { return Ok(None) };
    let path =
        picked.into_path().map_err(|e| CommandError::new("io", format!("저장할 경로를 읽지 못했습니다: {e}")))?;
    let target = path.clone();
    run(&state, move |s| s.write_export(&meeting_id, &format, &target)).await?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reveal_meeting(state: Svc<'_>, meeting_id: String) -> CommandResult<()> {
    run(&state, move |s| {
        let dir = s.meeting_folder(&meeting_id)?;
        crate::platform::reveal(&dir)
            .map_err(|e| CommandError::new("io", format!("폴더를 열지 못했습니다({}): {e}", dir.display())))
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_audio(
    state: Svc<'_>,
    meeting_id: String,
    delete_voice_samples: bool,
) -> CommandResult<wire::MeetingSummary> {
    run(&state, move |s| s.delete_audio(&meeting_id, delete_voice_samples)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_meeting(state: Svc<'_>, meeting_id: String) -> CommandResult<()> {
    run(&state, move |s| s.delete_meeting(&meeting_id)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn check_connectors(state: Svc<'_>) -> CommandResult<Vec<wire::ConnectorStatus>> {
    run(&state, |s| Ok(s.check_connectors())).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_connector_items(state: Svc<'_>, name: String, keys: Vec<String>) -> CommandResult<()> {
    run(&state, move |s| s.install_connector_items(&name, &keys)).await
}
