use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const BINARY_NAME: &str = "whisper-cli";
pub const REQUIRED_OPTIONS: [&str; 3] = ["-ojf", "--prompt", "-mc"];
pub const CARRY_OPTION: &str = "--carry-initial-prompt";

#[derive(Debug, Clone)]
pub struct Runtime {
    pub path: PathBuf,
    pub version: Option<String>,
    pub missing_options: Vec<&'static str>,
    pub has_carry_prompt: bool,
    pub has_dtw: bool,
    pub has_no_flash_attn: bool,
}

impl Runtime {
    pub fn usable(&self) -> bool {
        self.missing_options.is_empty()
    }
}

pub fn candidates(
    explicit: Option<&Path>,
    path_env: Option<&std::ffi::OsStr>,
    data_dir: Option<&Path>,
) -> Vec<PathBuf> {
    if let Some(p) = explicit {
        return vec![p.to_path_buf()];
    }
    let mut list: Vec<PathBuf> = Vec::new();
    if let Some(path_env) = path_env {
        list.extend(std::env::split_paths(path_env).map(|d| d.join(BINARY_NAME)));
    }
    list.push(PathBuf::from("/opt/homebrew/bin").join(BINARY_NAME));
    list.push(PathBuf::from("/usr/local/bin").join(BINARY_NAME));
    if let Some(d) = data_dir {
        list.push(d.join("runtime").join(BINARY_NAME));
    }
    list
}

pub fn find(explicit: Option<&Path>, data_dir: Option<&Path>) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH");
    candidates(explicit, path_env.as_deref(), data_dir)
        .into_iter()
        .find(|p| is_executable_file(p))
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn run_capture(path: &Path, arg: &str) -> Result<String, String> {
    let output = Command::new(path)
        .arg(arg)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("실행 파일을 실행할 수 없습니다({}): {e}", path.display()))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(text)
}

pub fn parse_version(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (_, rest) = line.split_once("version:")?;
        let v = rest.split_whitespace().next()?;
        Some(v.to_string())
    })
}

pub fn missing_options(help: &str) -> Vec<&'static str> {
    REQUIRED_OPTIONS
        .iter()
        .copied()
        .filter(|opt| !help_has_option(help, opt))
        .collect()
}

pub fn help_has_option(help: &str, option: &str) -> bool {
    help.split(|c: char| c.is_whitespace() || c == ',').any(|tok| tok == option)
}

pub fn probe(path: &Path) -> Result<Runtime, String> {
    let version = parse_version(&run_capture(path, "--version")?);
    let help = run_capture(path, "--help")?;
    Ok(Runtime {
        path: path.to_path_buf(),
        version,
        missing_options: missing_options(&help),
        has_carry_prompt: help_has_option(&help, CARRY_OPTION),
        has_dtw: help_has_option(&help, "--dtw"),
        has_no_flash_attn: help_has_option(&help, "-nfa"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELP: &str = "  -mc N,     --max-context N   x\n  -ojf,      --output-json-full  y\n             --prompt PROMPT   z\n";

    #[test]
    fn version_line() {
        let text = "load_backend: x\nwhisper.cpp version: 1.9.4\n";
        assert_eq!(parse_version(text).as_deref(), Some("1.9.4"));
        assert_eq!(parse_version("nothing"), None);
    }

    #[test]
    fn options_detected() {
        assert!(missing_options(HELP).is_empty());
        let partial = "  -mc N, --max-context N\n  -oj, --output-json\n";
        assert_eq!(missing_options(partial), vec!["-ojf", "--prompt"]);
        assert!(!help_has_option(HELP, CARRY_OPTION));
        assert!(help_has_option("--carry-initial-prompt [false]", CARRY_OPTION));
    }

    #[test]
    fn ojf_is_not_matched_by_oj_prefix() {
        assert!(!help_has_option("-oj, --output-json", "-ojf"));
    }

    #[test]
    fn candidate_order() {
        let list = candidates(None, Some("/a:/b".as_ref()), Some(Path::new("/d")));
        let names: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
        assert_eq!(
            names,
            vec![
                "/a/whisper-cli",
                "/b/whisper-cli",
                "/opt/homebrew/bin/whisper-cli",
                "/usr/local/bin/whisper-cli",
                "/d/runtime/whisper-cli"
            ]
        );
    }

    #[test]
    fn explicit_path_is_exclusive() {
        let list = candidates(Some(Path::new("/x/y")), Some("/a".as_ref()), None);
        assert_eq!(list, vec![PathBuf::from("/x/y")]);
    }
}
