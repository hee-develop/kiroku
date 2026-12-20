//! 녹음 중 시스템이 잠들지 않게 하는 보조. 값이 살아 있는 동안만 막는다.

pub struct KeepAwake {
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
}

impl KeepAwake {
    /// macOS는 `caffeinate`가 이 프로세스가 끝나면 스스로 끝나도록 묶어 실행한다.
    pub fn start() -> KeepAwake {
        #[cfg(target_os = "macos")]
        {
            let child = std::process::Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| eprintln!("잠들기 방지를 켜지 못했습니다: {e}"))
                .ok();
            KeepAwake { child }
        }
        #[cfg(not(target_os = "macos"))]
        {
            KeepAwake {}
        }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
