//! `grepum install claude`: put the skill, the code-navigator subagent and
//! the session-start hook where Claude Code finds them.
//!
//! - user scope:    $CLAUDE_CONFIG_DIR or ~/.claude   (every project)
//! - project scope: <worktree>/.claude                (commit it to share with the team)
//!
//! Files we write carry a marker line. We only overwrite files that have it
//! (or `--force`), and `settings.json` is merged: only our own hook entry is
//! added, updated or removed, everything else is left byte-for-byte in order.

use crate::paths;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const SKILL: &str = include_str!("../integrations/claude-code/skills/grepum/SKILL.md");
const REQ_SKILL: &str = include_str!("../integrations/claude-code/skills/grepum-requirements/SKILL.md");
const AGENT: &str = include_str!("../integrations/claude-code/agents/code-navigator.md");
/// Files installed under the Claude Code directory.
const FILES: &[(&str, &str)] = &[
    ("skills/grepum/SKILL.md", SKILL),
    ("skills/grepum-requirements/SKILL.md", REQ_SKILL),
    ("agents/code-navigator.md", AGENT),
];
const MARKER: &str = "<!-- installed by grepum; `grepum uninstall claude` removes it -->";
const HOOK_MATCHER: &str = "startup|resume|clear|compact";

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Scope {
    User,
    Project,
}

pub struct Options {
    pub scope: Scope,
    pub force: bool,
    pub dry_run: bool,
}

fn user_dir() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(d));
    }
    Ok(paths::home().context("cannot find home directory")?.join(".claude"))
}

pub fn claude_dir(scope: Scope, cwd: &Path) -> Result<PathBuf> {
    match scope {
        Scope::User => user_dir(),
        Scope::Project => Ok(crate::git::Repo::discover(cwd).context("--scope project must run inside a git worktree")?.toplevel.join(".claude")),
    }
}

/// Finds grepum on PATH, and is silent without it. Used for project scope,
/// whose settings.json is committed and shared: no paths of this machine, and
/// only syntax that means the same in sh, Git Bash and Windows PowerShell
/// (no `&&`, no `/dev/null`). Claude Code drops stderr when a hook exits 0.
const PATH_HOOK: &str = "grepum summary; exit 0";

/// The SessionStart hook. User scope pins this binary, so it works even if
/// PATH isn't set up for Claude Code, and falls back to PATH if it's gone.
fn hook(scope: Scope) -> Value {
    let exe = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    match exe.filter(|_| scope == Scope::User) {
        Some(exe) => user_hook(&paths::plain(&exe).to_string_lossy(), cfg!(windows)),
        None => json!({"type": "command", "command": PATH_HOOK, "timeout": 30}),
    }
}

/// On Windows, Claude Code runs hooks in Git Bash, or in PowerShell when Git
/// Bash isn't installed. PowerShell is always there, so ask for it.
// [impl->req~grepum.claude.hook~1]
fn user_hook(exe: &str, windows: bool) -> Value {
    if windows {
        let q = ps_quote(exe);
        let command = format!(
            "if (Test-Path -LiteralPath {q}) {{ & {q} summary }} elseif (Get-Command grepum -ErrorAction SilentlyContinue) {{ grepum summary }}; exit 0"
        );
        return json!({"type": "command", "shell": "powershell", "command": command, "timeout": 30});
    }
    let q = sh_quote(exe);
    json!({"type": "command", "command": format!("if [ -x {q} ]; then {q} summary; else grepum summary; fi; exit 0"), "timeout": 30})
}

/// PowerShell also ends a single-quoted string at a typographic quote.
fn ps_quote(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            out.push(c);
        }
    }
    out + "'"
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn is_our_hook(entry: &Value) -> bool {
    entry
        .get("command")
        .and_then(|c| c.as_str())
        .is_some_and(|c| c.contains("grepum") && c.contains(" summary"))
}

/// Remove our SessionStart entries. Containers are pruned only when *we*
/// emptied them; anything the user had (even empty) is left alone.
fn strip_hook(settings: &mut Value) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(|h| h.as_object_mut()) else { return false };
    let Some(groups) = hooks.get_mut("SessionStart").and_then(|s| s.as_array_mut()) else { return false };
    let mut emptied = vec![false; groups.len()];
    let mut changed = false;
    for (i, g) in groups.iter_mut().enumerate() {
        if let Some(list) = g.get_mut("hooks").and_then(|h| h.as_array_mut()) {
            let before = list.len();
            list.retain(|e| !is_our_hook(e));
            if list.len() != before {
                changed = true;
                emptied[i] = list.is_empty();
            }
        }
    }
    if !changed {
        return false;
    }
    let mut i = 0;
    groups.retain(|_| {
        i += 1;
        !emptied[i - 1]
    });
    if groups.is_empty() {
        hooks.remove("SessionStart");
        if hooks.is_empty() {
            settings.as_object_mut().unwrap().remove("hooks");
        }
    }
    true
}

// [impl->req~grepum.claude.settings~1]
fn read_settings(path: &Path) -> Result<Option<Value>> {
    // Only a missing file may be created: anything else holds the user's settings.
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) if e.kind() == ErrorKind::InvalidData => {
            bail!("{} isn't UTF-8 (PowerShell's `>` writes UTF-16); nothing changed, save it as UTF-8 and run this again", path.display())
        }
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    let text = text.trim_start_matches(paths::BOM);
    if text.trim().is_empty() {
        return Ok(Some(json!({})));
    }
    let v: Value = serde_json::from_str(text)
        .with_context(|| format!("{} is not valid JSON; fix it or add the hook by hand (see integrations/claude-code/hooks/hooks.json)", path.display()))?;
    if !v.is_object() {
        bail!("{} is not a JSON object; refusing to modify it", path.display());
    }
    Ok(Some(v))
}

/// User-scope settings get a backup; project-scope settings live in git, which is the backup.
fn write_settings(path: &Path, v: &Value, backup: bool, dry: bool) -> Result<()> {
    if dry {
        return Ok(());
    }
    if backup {
        std::fs::copy(path, path.with_extension("json.grepum.bak"))?;
    }
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("json.grepum.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(v)? + "\n")?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

enum FileAction {
    Created,
    Updated,
    Unchanged,
    SkippedForeign,
}

fn put_file(path: &Path, body: &str, opts: &Options) -> Result<FileAction> {
    // A binary built from a CRLF checkout carries CRLF; so may a checked-out project file.
    let content = format!("{}\n{MARKER}\n", body.trim_end()).replace("\r\n", "\n");
    let action = match std::fs::read(path).map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n")) {
        Err(e) if e.kind() == ErrorKind::NotFound => FileAction::Created,
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        Ok(old) if old == content => FileAction::Unchanged,
        Ok(old) if old.contains(MARKER) || opts.force => FileAction::Updated,
        Ok(_) => FileAction::SkippedForeign,
    };
    if matches!(action, FileAction::Created | FileAction::Updated) && !opts.dry_run {
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, content)?;
    }
    Ok(action)
}

pub fn install_claude(out: &mut impl Write, cwd: &Path, opts: &Options) -> Result<()> {
    let dir = claude_dir(opts.scope, cwd)?;
    let pre = if opts.dry_run { "would " } else { "" };
    writeln!(out, "Claude Code ({} scope): {}", if opts.scope == Scope::User { "user" } else { "project" }, dir.display())?;

    let settings_path = dir.join("settings.json");
    let existing = read_settings(&settings_path)?; // before writing anything, in case it can't be read
    for (rel, body) in FILES {
        let path = dir.join(rel);
        match put_file(&path, body, opts)? {
            FileAction::Created => writeln!(out, "  {pre}create  {rel}")?,
            FileAction::Updated => writeln!(out, "  {pre}update  {rel}")?,
            FileAction::Unchanged => writeln!(out, "  ok      {rel}")?,
            FileAction::SkippedForeign => writeln!(out, "  skip    {rel}  (exists and wasn't written by grepum; --force to replace)")?,
        }
    }

    let existed = existing.is_some();
    let mut settings = existing.unwrap_or_else(|| json!({}));
    let before = settings.clone();
    strip_hook(&mut settings);
    let entry = json!({
        "matcher": HOOK_MATCHER,
        "hooks": [hook(opts.scope)]
    });
    let obj = settings.as_object_mut().unwrap();
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() {
        bail!("{}: \"hooks\" is not an object; refusing to modify it", settings_path.display());
    }
    let ss = hooks.as_object_mut().unwrap().entry("SessionStart").or_insert_with(|| json!([]));
    match ss.as_array_mut() {
        Some(a) => a.push(entry),
        None => bail!("{}: \"hooks.SessionStart\" is not an array; refusing to modify it", settings_path.display()),
    }
    if settings == before {
        writeln!(out, "  ok      settings.json  (SessionStart hook)")?;
    } else {
        let backup = existed && opts.scope == Scope::User;
        write_settings(&settings_path, &settings, backup, opts.dry_run)?;
        let backup = if backup && !opts.dry_run { "; previous version saved as settings.json.grepum.bak" } else { "" };
        writeln!(out, "  {pre}{}  settings.json  (SessionStart hook{backup})", if existed { "update" } else { "create" })?;
    }

    if opts.scope == Scope::Project {
        writeln!(out, "\nCommit .claude/ to share this setup with your team.")?;
    }
    writeln!(out, "Start a new Claude Code session (or /clear) to pick it up.")?;
    Ok(())
}

pub fn uninstall_claude(out: &mut impl Write, cwd: &Path, opts: &Options) -> Result<()> {
    let dir = claude_dir(opts.scope, cwd)?;
    let pre = if opts.dry_run { "would " } else { "" };
    writeln!(out, "Claude Code ({} scope): {}", if opts.scope == Scope::User { "user" } else { "project" }, dir.display())?;
    for (rel, _) in FILES {
        let path = dir.join(rel);
        match std::fs::read_to_string(&path) {
            Ok(text) if text.contains(MARKER) || opts.force => {
                if !opts.dry_run {
                    std::fs::remove_file(&path)?;
                    if rel.starts_with("skills/") {
                        let _ = std::fs::remove_dir(path.parent().unwrap());
                    }
                }
                writeln!(out, "  {pre}remove  {rel}")?;
            }
            Ok(_) => writeln!(out, "  skip    {rel}  (not written by grepum; --force to remove)")?,
            Err(_) => {}
        }
    }
    let settings_path = dir.join("settings.json");
    if let Some(mut settings) = read_settings(&settings_path)? {
        if strip_hook(&mut settings) {
            if opts.scope == Scope::Project && settings == json!({}) {
                if !opts.dry_run {
                    std::fs::remove_file(&settings_path)?;
                }
                writeln!(out, "  {pre}remove  settings.json  (only held the grepum hook)")?;
            } else {
                write_settings(&settings_path, &settings, opts.scope == Scope::User, opts.dry_run)?;
                writeln!(out, "  {pre}update  settings.json  (removed SessionStart hook)")?;
            }
        }
    }
    if opts.scope == Scope::Project && !opts.dry_run {
        // Tidy directories we created; remove_dir only succeeds when they're empty.
        for d in ["skills", "agents", ""] {
            let _ = std::fs::remove_dir(dir.join(d));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // [test->req~grepum.claude.hook~1]
    #[test]
    fn hooks_fit_their_shell() {
        assert_eq!(hook(Scope::Project)["command"], PATH_HOOK);
        let win = user_hook(r"C:\Users\Pat O'Neil\.local\bin\grepum.exe", true);
        assert_eq!(win["shell"], "powershell");
        assert!(win["command"].as_str().unwrap().contains(r"& 'C:\Users\Pat O''Neil\.local\bin\grepum.exe' summary"), "{win}");
        let unix = user_hook("/a/it's/grepum", false);
        assert!(unix["shell"].is_null());
        assert!(unix["command"].as_str().unwrap().contains(r"'/a/it'\''s/grepum' summary"), "{unix}");
        assert!([hook(Scope::Project), win, unix].iter().all(is_our_hook));
    }

    // Hooks written by earlier versions have to be found, or updating leaves two.
    #[test]
    fn older_hooks_are_recognised() {
        for c in [
            "command -v grepum >/dev/null 2>&1 && grepum summary 2>/dev/null || true",
            "if [ -x '/c/x/grepum.exe' ]; then '/c/x/grepum.exe' summary 2>/dev/null; else true; fi; true",
        ] {
            assert!(is_our_hook(&json!({"type": "command", "command": c})));
        }
    }

    #[test]
    fn merge_keeps_foreign_hooks_and_is_idempotent() {
        let mut s: Value = serde_json::from_str(
            r#"{"model":"opus","hooks":{"SessionStart":[{"matcher":"startup","hooks":[{"type":"command","command":"echo hi"}]}],"PreToolUse":[]}}"#,
        )
        .unwrap();
        for _ in 0..2 {
            strip_hook(&mut s);
            let ss = s["hooks"]["SessionStart"].as_array_mut().unwrap();
            ss.push(json!({"matcher": HOOK_MATCHER, "hooks": [{"type": "command", "command": "'/x/grepum' summary"}]}));
        }
        assert_eq!(s["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
        assert!(strip_hook(&mut s));
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"model":"opus","hooks":{"SessionStart":[{"matcher":"startup","hooks":[{"type":"command","command":"echo hi"}]}],"PreToolUse":[]}}"#
        );
    }

    #[test]
    fn strip_leaves_foreign_empty_containers() {
        let mut s = json!({"hooks": {"SessionStart": [{"matcher": "x", "hooks": []}]}, "x": 1});
        assert!(!strip_hook(&mut s));
        assert_eq!(s, json!({"hooks": {"SessionStart": [{"matcher": "x", "hooks": []}]}, "x": 1}));
    }

    #[test]
    fn strip_removes_containers_it_emptied() {
        let mut s = json!({"hooks": {"SessionStart": [{"matcher": HOOK_MATCHER, "hooks": [{"type": "command", "command": "grepum summary"}]}]}});
        assert!(strip_hook(&mut s));
        assert_eq!(s, json!({}));
    }
}
