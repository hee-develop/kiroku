//! 운영체제별 작은 동작.

use std::path::Path;
use std::process::Command;

use serde::Serialize;

/// 마이크 권한(`app.md` 3장). 제한(restricted)은 사용자가 바꿀 수 없으므로 `Denied`로 묶는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MicPermission {
    Granted,
    Denied,
    Undetermined,
}

impl MicPermission {
    pub fn as_str(self) -> &'static str {
        match self {
            MicPermission::Granted => "granted",
            MicPermission::Denied => "denied",
            MicPermission::Undetermined => "undetermined",
        }
    }
}

/// 지금의 마이크 권한. 권한 창을 띄우지 않는다.
pub fn mic_permission() -> MicPermission {
    #[cfg(target_os = "macos")]
    {
        macos::status()
    }
    #[cfg(not(target_os = "macos"))]
    {
        MicPermission::Granted
    }
}

/// `Undetermined`면 운영체제의 권한 창을 띄우고 사용자가 답할 때까지 기다린 뒤 결과를 돌려준다. 오래 막히므로 메인 스레드에서 호출하면 안 된다.
pub fn request_mic_permission() -> MicPermission {
    #[cfg(target_os = "macos")]
    {
        macos::request()
    }
    #[cfg(not(target_os = "macos"))]
    {
        MicPermission::Granted
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::mpsc;
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};

    use super::MicPermission;

    pub fn status() -> MicPermission {
        // SAFETY: 상수 `AVMediaTypeAudio`는 AVFoundation이 정의한 전역 값이고, 클래스 메서드는 인자로 그 값만 받는다.
        let raw = unsafe {
            let Some(media) = AVMediaTypeAudio else { return MicPermission::Denied };
            AVCaptureDevice::authorizationStatusForMediaType(media)
        };
        match raw {
            AVAuthorizationStatus::Authorized => MicPermission::Granted,
            AVAuthorizationStatus::NotDetermined => MicPermission::Undetermined,
            _ => MicPermission::Denied,
        }
    }

    pub fn request() -> MicPermission {
        if status() != MicPermission::Undetermined {
            return status();
        }
        let (tx, rx) = mpsc::channel::<bool>();
        let handler = RcBlock::new(move |granted: Bool| {
            let _ = tx.send(granted.as_bool());
        });
        // SAFETY: 완료 핸들러는 임의의 큐에서 한 번 호출된다. 블록은 이 호출 동안 살아 있고 AVFoundation이 필요하면 복사해 둔다.
        unsafe {
            let Some(media) = AVMediaTypeAudio else { return MicPermission::Denied };
            AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &handler);
        }
        // 사용자가 답할 때까지 기다린다. 답한 뒤에는 운영체제가 알려 준 상태를 다시 읽는다.
        match rx.recv_timeout(Duration::from_secs(60 * 60)) {
            Ok(true) => MicPermission::Granted,
            _ => status(),
        }
    }
}

/// 개발용 확인: 디버그 빌드에서 환경 변수 `KIROKU_DEBUG_NO_OPEN`이 있으면 Finder나 시스템 설정을 실제로 열지 않는다(시험이 사용자의 화면을 건드리지 않게 한다).
fn spawn(cmd: &mut Command) -> std::io::Result<()> {
    #[cfg(debug_assertions)]
    if std::env::var_os("KIROKU_DEBUG_NO_OPEN").is_some() {
        return Ok(());
    }
    cmd.spawn().map(|_| ())
}

pub fn reveal(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("/usr/bin/open");
        c.arg("-R").arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", path.display()));
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    spawn(&mut cmd)
}

/// 폴더 자체를 연다(`reveal`은 상위 폴더에서 선택해 보여 준다).
pub fn open_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("/usr/bin/open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    spawn(&mut cmd)
}

/// 시스템 설정의 마이크 권한 화면을 연다. 마이크 권한이라는 개념이 없는 운영체제에서는 아무것도 하지 않는다.
pub fn open_mic_settings() -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("/usr/bin/open");
        cmd.arg("x-apple.systemsettings:com.apple.preference.security?Privacy_Microphone");
        spawn(&mut cmd)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}
