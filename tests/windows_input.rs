//! Files and paths as Windows tools write them: CRLF, byte order marks,
//! backslashes, upper-case extensions, folders with spaces. Runs everywhere.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BOM: &str = "\u{feff}";

fn git(root: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
}

fn repo(name: &str, files: &[(&str, String)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("grepum windows {name} {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    git(&root, &["init", "-q"]);
    root
}

fn grepum(root: &Path, args: &[&str], stdin: &[u8]) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_grepum"))
        .args(args)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "grepum {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn sample() -> Vec<(&'static str, String)> {
    vec![
        ("src/app.py", "def main():\n    helper()\n\n\ndef helper():\n    pass\n".into()),
        ("docs/plan.md", "# Plan\n\nText.\n".into()),
    ]
}

#[test]
fn byte_order_marks_hide_nothing() {
    let root = repo("bom", &[
        ("rules.md", format!("{BOM}# Rule one\r\n`req~shop.one~1`\r\n\r\nThe shop SHALL open.\r\n")),
        ("tsconfig.json", format!("{BOM}{{\"compilerOptions\":{{\"baseUrl\":\".\",\"paths\":{{\"#lib/*\":[\"src/lib/*\"]}}}}}}")),
        ("src/lib/h.ts", "export function helper() { return 1 }\n".into()),
        ("src/other.ts", "export function helper() { return 2 }\n".into()),
        ("src/main.ts", "import { helper } from \"#lib/h\"\nexport function main() { return helper() }\n".into()),
        ("NATIVE.CPP", "int native() { return 0; }\n".into()),
    ]);
    assert!(grepum(&root, &["req", "list"], b"").contains("shop.one~1"));
    assert!(grepum(&root, &["callees", "main"], b"").contains("src/lib/h.ts:1"));
    assert!(grepum(&root, &["outline", "NATIVE.CPP"], b"").contains("native"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn backslashes_and_absolute_paths_name_files() {
    let root = repo("paths", &sample());
    // As git reports it: on macOS the temporary directory is a link.
    let top = root.canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let main = "def main():";
    for target in [r"src\app.py:2".to_string(), r".\src\app.py:2".into(), format!("{top}/src/app.py:2"), r"src\app.py:main".into()] {
        assert!(grepum(&root, &["show", &target], b"").contains(main), "{target}");
    }
    for target in [r"docs\plan.md".to_string(), r".\docs\plan.md".into(), format!("{top}/docs/plan.md")] {
        assert!(grepum(&root, &["outline", &target], b"").contains("Plan"), "{target}");
    }
    // `rg -n` output through a PowerShell pipe: byte order mark, CRLF, other code pages.
    let mut piped = format!("{BOM}{top}/src/app.py:2:    helper()\r\n").into_bytes();
    piped.extend(b"caf\xe9\r\nsrc\\app.py:6:    pass\r\n");
    let out = grepum(&root, &["show", "-"], &piped);
    assert!(out.contains(main) && out.contains("def helper():"), "{out}");
    if cfg!(windows) {
        let lower = format!("{}{}", top[..1].to_lowercase(), &top[1..]);
        assert!(grepum(&root, &["show", &format!(r"{lower}\src\app.py:2")], b"").contains(main));
    }
    let _ = std::fs::remove_dir_all(&root);
}

// [test->req~grepum.cache.content~1]
#[test]
fn crlf_checkout_has_the_facts_of_its_blob() {
    let c = "API iter_t* create_iterator(\n    db_t* db, const options_t* options);\n\nint use() { return 1; }\n";
    let md = "# Rule one\n`req~shop.one~1`\n\nThe shop\nSHALL open.\n\n- Valid: 2026-01-01..\n";
    let root = repo("crlf", &[
        ("lf/a.h", c.into()),
        ("crlf/a.h", c.replace('\n', "\r\n")),
        ("bom/a.h", format!("{BOM}{c}")),
        ("lf/a.md", md.into()),
        ("crlf/a.md", md.replace('\n', "\r\n")),
        ("bom/a.md", format!("{BOM}{md}")),
    ]);
    for file in ["a.h", "a.md"] {
        let facts = |dir: &str| grepum(&root, &["facts", &format!("{dir}/{file}")], b"");
        assert!(facts("lf").contains(if file == "a.h" { "use" } else { "shop.one" }));
        assert_eq!(facts("lf"), facts("crlf"), "{file}");
        assert_eq!(facts("lf"), facts("bom"), "{file}");
    }
    assert!(!grepum(&root, &["show", "crlf/a.h:4"], b"").contains('\r'));
    let _ = std::fs::remove_dir_all(&root);
}
