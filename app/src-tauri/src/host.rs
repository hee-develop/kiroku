//! 서비스가 바깥(창, 메뉴바, 이벤트)에 일을 시키는 통로. Tauri 구현은 `app_host.rs`에 있고 시험은 기록하는 구현을 쓴다.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

pub trait Host: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: Value);
    fn show_main_window(&self);
    /// 녹음이 시작되거나 끝났을 때. 메뉴바 표시와 잠들기 방지를 바꾼다.
    fn recording_changed(&self, recording: bool);
    /// 저장 위치가 바뀌었을 때. 재생 범위를 바꾼다. 처음 정해질 때는 `old`가 없다.
    fn storage_root_changed(&self, old: Option<&Path>, new: &Path);
}

pub fn emit<T: Serialize>(host: &dyn Host, event: &str, payload: &T) {
    host.emit(event, serde_json::to_value(payload).unwrap_or(Value::Null));
}
