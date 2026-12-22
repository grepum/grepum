//! Paths as other programs write them. Inside grepum a file is always
//! `src/a.rs`: relative to the worktree, with `/`. Git, shells, editors and
//! Windows itself spell the same file differently; the translations live here,
//! as plain string functions so that every platform tests all of them.

use std::path::{Path, PathBuf};

/// UTF-8 byte order mark, which Windows editors and PowerShell put first.
pub const BOM: char = '\u{feff}';

/// The home directory. On Windows that's the profile, as for Claude Code: Git
/// Bash may set `HOME` to something else, such as a network drive.
pub fn home() -> Option<PathBuf> {
    let vars = if cfg!(windows) { ["USERPROFILE", "HOME"] } else { ["HOME", "USERPROFILE"] };
    vars.iter().filter_map(std::env::var_os).find(|v| !v.is_empty()).map(PathBuf::from)
}

/// An absolute path printed by git.
pub fn from_git(p: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { windows_path(p) } else { p.to_string() })
}

/// Git prints `C:/x/y` on Windows, and the git of MSYS2 and Cygwin `/c/x/y` or
/// `/cygdrive/c/x/y`, which no Windows program can open.
fn windows_path(p: &str) -> String {
    let unix = p.strip_prefix("/cygdrive").unwrap_or(p).as_bytes();
    let p = match unix {
        [b'/', d, rest @ ..] if d.is_ascii_alphabetic() && matches!(rest, [] | [b'/', ..]) => {
            format!("{}:{}", d.to_ascii_uppercase() as char, if rest.is_empty() { "/" } else { &p[p.len() - rest.len()..] })
        }
        _ => p.to_string(),
    };
    p.replace('/', "\\")
}

/// `canonicalize` returns `\\?\C:\x` on Windows. PowerShell, Explorer and bash
/// can't use that form, so drop the prefix.
pub fn plain(p: &Path) -> PathBuf {
    match p.to_str() {
        Some(s) => PathBuf::from(without_verbatim(s)),
        None => p.to_path_buf(),
    }
}

fn without_verbatim(p: &str) -> String {
    match p.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => p.strip_prefix(r"\\?\").unwrap_or(p).to_string(),
    }
}

/// `file://` URL of an absolute path.
pub fn file_url(p: &Path) -> String {
    let p = plain(p).to_string_lossy().replace('\\', "/");
    let p = p.replace('%', "%25").replace(' ', "%20").replace('#', "%23").replace('?', "%3F");
    // `/x` -> file:///x, `C:/x` -> file:///C:/x, `//server/x` -> file://server/x
    match p.strip_prefix("//") {
        Some(share) => format!("file://{share}"),
        None => format!("file:///{}", p.trim_start_matches('/')),
    }
}

/// Text naming files (a target, a line of `rg -n` output) with those files as
/// grepum names them: `/` as separator, and absolute paths into the worktree
/// made relative to it.
pub fn relative(text: &str, toplevel: &Path) -> String {
    relative_to(text, &toplevel.to_string_lossy(), cfg!(windows))
}

fn relative_to(text: &str, toplevel: &str, ignore_case: bool) -> String {
    let text = text.trim_start_matches(BOM).trim().replace('\\', "/");
    let top = toplevel.replace('\\', "/");
    let top = top.trim_end_matches('/');
    if top.is_empty() {
        return text;
    }
    // Editors and shells disagree on `C:` and `c:`. ASCII case keeps byte offsets.
    let fold = |s: &str| if ignore_case { s.to_ascii_lowercase() } else { s.to_string() };
    let (hay, needle) = (fold(&text), fold(top));
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, _) in hay.match_indices(&needle) {
        let starts = !hay[..at].ends_with(|c: char| c.is_alphanumeric() || c == '/');
        let rest = &hay[at + needle.len()..];
        if at >= done && starts && (rest.is_empty() || rest.starts_with('/')) {
            out.push_str(&text[done..at]);
            done = (at + needle.len() + 1).min(text.len());
        }
    }
    out.push_str(&text[done..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_paths_become_windows_paths() {
        for (git, windows) in [
            ("C:/Users/me/repo/.git", r"C:\Users\me\repo\.git"),
            ("/c/Users/me/repo", r"C:\Users\me\repo"),
            ("/cygdrive/d/repo", r"D:\repo"),
            ("/d", r"D:\"),
            ("//server/share/repo", r"\\server\share\repo"),
            ("/home/me/repo", r"\home\me\repo"),
        ] {
            assert_eq!(windows_path(git), windows);
        }
    }

    #[test]
    fn verbatim_prefix_is_dropped() {
        assert_eq!(without_verbatim(r"\\?\C:\Users\me\grepum.exe"), r"C:\Users\me\grepum.exe");
        assert_eq!(without_verbatim(r"\\?\UNC\srv\share\grepum.exe"), r"\\srv\share\grepum.exe");
        assert_eq!(without_verbatim("/usr/local/bin/grepum"), "/usr/local/bin/grepum");
    }

    #[test]
    fn file_urls() {
        assert_eq!(file_url(Path::new("/a b/#1.html")), "file:///a%20b/%231.html");
        assert_eq!(file_url(Path::new(r"\\?\C:\John Smith\g.html")), "file:///C:/John%20Smith/g.html");
        assert_eq!(file_url(Path::new(r"\\?\UNC\srv\share\g.html")), "file://srv/share/g.html");
    }

    #[test]
    fn absolute_paths_become_relative() {
        let top = r"C:\Users\John Smith\repo";
        for (text, want) in [
            (r"C:\Users\John Smith\repo\src\a.rs:10", "src/a.rs:10"),
            ("c:/users/john smith/repo/src/a.rs:10: fn a()", "src/a.rs:10: fn a()"),
            ("fn a  C:/Users/John Smith/repo/a.rs:1  C:/Users/John Smith/repo/b.rs:2", "fn a  a.rs:1  b.rs:2"),
            (top, ""),
            (r"C:\Users\John Smith\repo2\a.rs:1", "C:/Users/John Smith/repo2/a.rs:1"),
            (r".\src\a.rs:3", "./src/a.rs:3"),
            ("\u{feff}src/a.rs:3\r", "src/a.rs:3"),
        ] {
            assert_eq!(relative_to(text, top, true), want);
        }
        assert_eq!(relative_to("/other/repo/a.rs:1", "/repo", false), "/other/repo/a.rs:1");
        assert_eq!(relative_to("/Repo/a.rs:1", "/repo", false), "/Repo/a.rs:1");
        assert_eq!(relative_to("a.rs:1", "/", false), "a.rs:1");
    }
}
