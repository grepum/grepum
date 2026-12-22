//! The SessionStart hook `grepum install claude` writes must actually run in
//! the shells Claude Code uses (sh, Git Bash, Windows PowerShell) and print the
//! summary, and installing must never lose the user's settings.

use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn bash() -> PathBuf {
    if cfg!(windows) {
        // Not System32\bash.exe, which is WSL.
        for c in [r"C:\Program Files\Git\bin\bash.exe", r"C:\Program Files\Git\usr\bin\bash.exe"] {
            if Path::new(c).exists() {
                return c.into();
            }
        }
    }
    "bash".into()
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// Run a command the way Claude Code does in that shell.
fn run_in(shell: &str, cmd: &str, dir: &Path, path: &OsStr) -> Output {
    let mut c = if shell == "powershell" {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command"]).env_remove("PSModulePath");
        c
    } else {
        let mut c = Command::new(bash());
        c.arg("-c");
        c
    };
    c.arg(cmd).current_dir(dir).env("PATH", path).output().unwrap()
}

fn hook_in(settings: &Path) -> Value {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(settings).unwrap()).unwrap();
    v["hooks"]["SessionStart"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["hooks"].as_array().unwrap().iter())
        .find(|h| h["command"].as_str().unwrap().contains("grepum"))
        .expect("no grepum hook written")
        .clone()
}

// [test->req~grepum.claude.hook~1]
#[test]
fn generated_session_hooks_run_in_their_shells() {
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_grepum"));
    let root = std::env::temp_dir().join(format!("grepum-hook-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let repo = root.join("repo");
    let config = root.join("claude-config");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    git(&repo, &["init", "-q"]);
    std::fs::write(repo.join("app.py"), "def main():\n    helper()\n\ndef helper():\n    pass\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "init"]);

    let mut path = vec![exe.parent().unwrap().to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    let path = std::env::join_paths(path).unwrap();

    for (scope, settings) in [("user", config.join("settings.json")), ("project", repo.join(".claude").join("settings.json"))] {
        let ok = Command::new(&exe)
            .args(["install", "claude", "--scope", scope])
            .current_dir(&repo)
            .env("CLAUDE_CONFIG_DIR", &config)
            .output()
            .unwrap();
        assert!(ok.status.success(), "install {scope}: {}", String::from_utf8_lossy(&ok.stderr));
        let hook = hook_in(&settings);
        let cmd = hook["command"].as_str().unwrap();
        assert!(!cmd.contains(r"\\?\"), "{scope} hook has a verbatim Windows path: {cmd}");
        // The hook's own shell; without one, Windows may use either.
        let shells = match hook["shell"].as_str() {
            Some(s) => vec![s],
            None if cfg!(windows) => vec!["bash", "powershell"],
            None => vec!["bash"],
        };
        if scope == "project" {
            assert!(!cmd.contains(['/', '\\']) && hook["shell"].is_null(), "project hook isn't portable: {hook}");
        }
        for shell in shells {
            let out = run_in(shell, cmd, &repo, &path);
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && stdout.contains("grepum code graph"),
                "{scope} hook failed in {shell}.\ncommand: {cmd}\nstdout: {stdout}\nstderr: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            // Not a repository: nothing to say, and no error for the user to see.
            let out = run_in(shell, cmd, &root, &path);
            assert!(out.status.success() && out.stdout.is_empty(), "{scope} hook outside a repository in {shell}: {out:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

// [test->req~grepum.claude.settings~1]
#[test]
fn install_keeps_settings_it_cannot_read() {
    let config = std::env::temp_dir().join(format!("grepum-settings-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&config);
    std::fs::create_dir_all(&config).unwrap();
    let settings = config.join("settings.json");
    let install = || Command::new(env!("CARGO_BIN_EXE_grepum")).args(["install", "claude"]).env("CLAUDE_CONFIG_DIR", &config).output().unwrap();
    let text = r#"{"permissions":{"deny":["Read(.env)"]}}"#;

    // What `>` writes in Windows PowerShell: UTF-16 with a byte order mark.
    let utf16: Vec<u8> = "\u{feff}".encode_utf16().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&settings, &utf16).unwrap();
    let out = install();
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("UTF-8"), "{out:?}");
    assert_eq!(std::fs::read(&settings).unwrap(), utf16);
    assert!(!config.join("skills").exists(), "a refused install must not leave files behind");

    // UTF-8 with a byte order mark is fine.
    std::fs::write(&settings, format!("\u{feff}{text}")).unwrap();
    let out = install();
    assert!(out.status.success(), "{out:?}");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v["permissions"]["deny"][0], "Read(.env)");
    hook_in(&settings);

    let skill = std::fs::read_to_string(config.join("skills/grepum/SKILL.md")).unwrap();
    assert!(!skill.contains('\r'), "installed files use LF");
    let _ = std::fs::remove_dir_all(&config);
}
