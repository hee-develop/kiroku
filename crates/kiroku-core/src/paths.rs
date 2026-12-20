use std::path::{Path, PathBuf};

/// 앱이 쓰는 폴더들. 시험은 `Paths::under`로 임시 폴더 안에 만든다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// `~/Library/Application Support/kiroku`
    pub app_dir: PathBuf,
    /// `~/Library/Caches/kiroku`
    pub cache_dir: PathBuf,
    /// 커넥터 폴더들이 들어 있는 폴더
    pub connectors_dir: PathBuf,
    /// 있으면 OS 휴지통 대신 이 폴더로 옮긴다
    pub trash_dir: Option<PathBuf>,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

impl Paths {
    /// `KIROKU_APP_DIR`, `KIROKU_CACHE_DIR`, `KIROKU_CONNECTORS_DIR`, `KIROKU_TRASH_DIR`를 읽는다.
    pub fn from_env() -> Paths {
        let home = env_path("HOME").unwrap_or_else(|| PathBuf::from("."));
        let app_dir = env_path("KIROKU_APP_DIR")
            .unwrap_or_else(|| home.join("Library/Application Support/kiroku"));
        let cache_dir =
            env_path("KIROKU_CACHE_DIR").unwrap_or_else(|| home.join("Library/Caches/kiroku"));
        let connectors_dir =
            env_path("KIROKU_CONNECTORS_DIR").unwrap_or_else(|| app_dir.join("connectors"));
        Paths {
            app_dir,
            cache_dir,
            connectors_dir,
            trash_dir: env_path("KIROKU_TRASH_DIR"),
        }
    }

    /// `root` 아래에 `app`, `cache`, `trash` 폴더를 두는 배치.
    pub fn under(root: &Path) -> Paths {
        let app_dir = root.join("app");
        Paths {
            connectors_dir: app_dir.join("connectors"),
            app_dir,
            cache_dir: root.join("cache"),
            trash_dir: Some(root.join("trash")),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.app_dir.join("settings.json")
    }

    pub fn index_file(&self) -> PathBuf {
        self.app_dir.join("index.sqlite")
    }

    pub fn connector_data_dir(&self, name: &str) -> PathBuf {
        self.app_dir.join("connector-data").join(name)
    }

    pub fn log_file(&self, connector: &str) -> PathBuf {
        self.app_dir
            .join("logs")
            .join(format!("connector-{connector}.log"))
    }

    pub fn convert_dir(&self, meeting_id: &str) -> PathBuf {
        self.cache_dir.join(meeting_id)
    }
}
