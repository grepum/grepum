//! `grepum req`, `grepum doc`, and what they add to `show`, `refs`, `find`,
//! `diff` and `log`: a small payroll repository, driven through the binary.
//!
//! The rules under test are in docs/requirements/requirements-engine.md.

use std::path::{Path, PathBuf};
use std::process::Command;

fn write(root: &Path, rel: &str, body: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let ok = Command::new("git").current_dir(root).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
}

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    /// stdout, stderr and exit status.
    fn run(&self, args: &[&str]) -> (String, String, i32) {
        let o = Command::new(env!("CARGO_BIN_EXE_grepum")).arg("-C").arg(&self.0).args(args).output().unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
        (text(&o.stdout), text(&o.stderr), o.status.code().unwrap_or(-1))
    }

    fn ok(&self, args: &[&str]) -> String {
        let (out, err, code) = self.run(args);
        assert_eq!(code, 0, "{args:?}: {out}{err}");
        out
    }

    fn edit(&self, rel: &str, from: &str, to: &str) {
        let s = std::fs::read_to_string(self.0.join(rel)).unwrap();
        assert!(s.contains(from), "{rel} has no {from:?}");
        write(&self.0, rel, &s.replace(from, to));
    }
}

const OVERTIME: &str = "\
# Overtime

## Weekly hours
`req~pay.time.hours~1`

The engine SHALL sum all booked hours of an ISO week.

## Premium until 2025
`req~pay.overtime.premium~1`

WHEN weekly hours exceed 40, the engine SHALL pay a 20% premium.

- Valid: ..2025-12-31
- Depends: req~pay.time.hours~1

## Premium
`req~pay.overtime.premium~2`

WHEN weekly hours exceed the contractual threshold,
the engine SHALL pay a 25% premium on the excess hours.

- Valid: 2026-01-01..
- Depends: req~pay.time.hours~1
- Cases: cases/ot.csv

## Payslip line
`req~pay.payslip.overtime~1`

The payslip SHALL show overtime as its own line.

- Depends: req~pay.overtime.premium~2
- Status: draft
";

const CODE: &str = "\
/** Sums hours. */
// [impl->req~pay.time.hours~1]
export function weeklyHours(xs: number[]): number {
  return xs.length
}

// [impl->req~pay.overtime.premium~1]
// [impl->req~pay.overtime.premium~2]
export const premium = (h: number): number => weeklyHours([h])

export const text = '// [impl->req~pay.nowhere~1]'
";

const TEST: &str = "\
import { premium, weeklyHours } from '../src/overtime'

// [test->req~pay.time.hours~1]
it('sums hours', () => { weeklyHours([1]) })

// [test->req~pay.overtime.premium~1]
it('old premium', () => { premium(41) })
// [test->req~pay.overtime.premium~2]
it('new premium', () => { premium(45) })
";

fn setup(name: &str) -> Repo {
    let root = std::env::temp_dir().join(format!("grepum-req-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write(&root, "requirements/overtime.md", OVERTIME);
    write(&root, "requirements/cases/ot.csv", "hours,pay\n45,25\n");
    write(&root, "docs/plan.md", "# Rollout\n\n## Phase 2\n\nShip req~pay.overtime.premium~2 after the pilot. See [hours](../requirements/overtime.md#weekly-hours).\n");
    write(&root, "src/overtime.ts", CODE);
    write(&root, "tests/overtime.test.ts", TEST);
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "start"]);
    Repo(root)
}

// [test->req~grepum.req.format~1]
#[test]
fn finds_rules_with_their_sentence_and_coverage() {
    let r = setup("find");
    let out = r.ok(&["req", "find", "overtime", "premiums"]);
    assert!(out.starts_with("req~pay.overtime.premium~"), "{out}");
    assert!(out.contains("WHEN weekly hours exceed the contractual threshold, the engine SHALL pay a 25% premium on the excess hours."), "{out}");
    assert!(out.contains("[impl 1, test 1; valid 2026-01-01..; depends on pay.time.hours]"), "{out}");
    let old = r.ok(&["req", "find", "premium", "--on", "2025-06-30"]);
    assert!(old.contains("premium~1") && !old.contains("premium~2"), "{old}");
    assert_eq!(r.run(&["req", "find", "x", "--on", "June"]).2, 1);
    assert_eq!(r.ok(&["req", "list", "pay.overtime"]).matches("SHALL pay a").count(), 2);
    // The text of a commit, not of the worktree.
    r.edit("requirements/overtime.md", "25% premium", "30% premium");
    assert!(r.ok(&["req", "find", "contractual"]).contains("30% premium"));
    assert!(r.ok(&["--rev", "HEAD", "req", "find", "contractual"]).contains("25% premium"));
    r.edit("requirements/overtime.md", "SHALL sum", "sums");
    let (out, _, code) = r.run(&["req", "check"]);
    assert!(code == 1 && out.contains("no SHALL"), "{out}");
}

#[test]
fn large_sets_are_summed_up_by_area() {
    let r = setup("areas");
    assert!(!r.ok(&["req", "list", "--not", "premiums"]).contains("premium"));
    let many: String = (0..60).map(|i| format!("## Rule {i} of crews\nreq~pay.crew.r{i}~1\n\nThe engine SHALL {i}.\n\n")).collect();
    write(&r.0, "requirements/crew.md", &many);
    let out = r.ok(&["req", "list"]);
    assert!(out.starts_with("64 requirements in 4 areas") && out.contains("pay.crew        60  Rule 0 of crews;"), "{out}");
    assert_eq!(r.ok(&["req", "list", "--not", "crew"]).lines().count(), 4);
    assert_eq!(r.ok(&["req", "list", "--all"]).lines().count(), 64);
    assert!(r.ok(&["req", "list", "pay.crew"]).starts_with("60 requirements in 60 areas"));
}

// [test->req~grepum.req.tags~1]
#[test]
fn tags_link_code_and_tests() {
    let r = setup("tags");
    let out = r.ok(&["refs", "req~pay.overtime.premium~2"]);
    assert!(out.contains("impl        premium  src/overtime.ts:9"), "{out}");
    assert!(out.contains("test        tests/overtime.test.ts:9  it('new premium'"), "{out}");
    assert!(out.contains("needed-by   req~pay.payslip.overtime~1"), "{out}");
    assert!(out.contains("mention     Rollout > Phase 2  docs/plan.md:5"), "{out}");
    // From the code's side.
    assert!(r.ok(&["show", "premium"]).contains("implements req~pay.overtime.premium~2  Premium  requirements/overtime.md:16"));
    // By bare name, by place, and piped.
    assert!(r.ok(&["show", "pay.time.hours"]).contains("ISO week"));
    assert!(r.ok(&["show", "requirements/overtime.md:6"]).contains("req~pay.time.hours~1"));
    // The tag in a string names nothing.
    assert!(!r.run(&["req", "check"]).0.contains("nowhere"));
}

// [test->req~grepum.req.tags~1]
#[test]
fn tags_in_every_language() {
    let r = setup("langs");
    write(&r.0, "a.py", "class Pay:\n    # [impl->req~pay.time.hours~1]\n    @staticmethod\n    def py_above(h):\n        return h\n\n    def py_inside(self):\n        x = 1  # [impl->req~pay.time.hours~1]\n        return x\n\ndef py_doc():\n    \"\"\"Doc. [impl->req~pay.time.hours~1]\"\"\"\n");
    write(&r.0, "b.rs", "/// Doc.\n// [impl->req~pay.time.hours~1]\n#[inline]\npub fn rs_above() {}\n\nmod t {\n    // [test->req~pay.time.hours~1]\n    #[test]\n    fn rs_test() {}\n}\n");
    write(&r.0, "c.go", "package c\n\n// [impl->req~pay.time.hours~1]\nfunc GoAbove() {}\n");
    write(&r.0, "d.cpp", "/* [impl->req~pay.time.hours~1] */\nint cpp_above(int a) { return a; }\n");
    let out = r.ok(&["refs", "req~pay.time.hours~1"]);
    for (name, at) in [("Pay.py_above", "a.py:4"), ("Pay.py_inside", "a.py:8"), ("py_doc", "a.py:1"), ("rs_above", "b.rs:4"), ("rs_test", "b.rs:9"), ("GoAbove", "c.go:4"), ("cpp_above", "d.cpp:2")] {
        assert!(out.lines().any(|l| l.contains(&format!("{name}  {at}"))), "{name} {at} in:\n{out}");
    }
}

// [test->req~grepum.req.coverage~1]
#[test]
fn check_reports_missing_code_and_tests() {
    let r = setup("coverage");
    assert!(r.ok(&["req", "check"]).contains("4 requirement(s): 3 covered, 1 draft; 0 error(s), 0 warning(s)"));
    r.edit("requirements/overtime.md", "- Status: draft\n", "");
    let (out, _, code) = r.run(&["req", "check"]);
    assert_eq!(code, 1);
    assert!(out.contains("uncovered") && out.contains("req~pay.payslip.overtime~1  Payslip line: no impl, no test"), "{out}");
    // Another area is still fine.
    r.ok(&["req", "check", "pay.time"]);
    r.edit("requirements/overtime.md", "- Depends: req~pay.overtime.premium~2\n", "- Depends: req~pay.overtime.premium~2\n- Needs: none\n");
    r.ok(&["req", "check"]);
    std::fs::remove_file(r.0.join("requirements/cases/ot.csv")).unwrap();
    assert!(r.run(&["req", "check"]).0.contains("missing-file"));
    // The commit still has it.
    r.ok(&["--rev", "HEAD", "req", "check"]);
    let (json, _, code) = r.run(&["--json", "req", "check"]);
    assert!(code == 1 && json.contains("\"ok\": false"), "{json}");
}

// [test->req~grepum.req.stale~1]
#[test]
fn raising_a_revision_makes_references_stale() {
    let r = setup("stale");
    r.edit("requirements/overtime.md", "`req~pay.time.hours~1`", "`req~pay.time.hours~2`");
    let (out, _, code) = r.run(&["req", "check"]);
    assert_eq!(code, 1);
    let stale: Vec<&str> = out.lines().filter(|l| l.contains(" stale ")).collect();
    assert_eq!(stale.len(), 4, "{out}"); // the code, the test, and two Depends
    assert!(stale.iter().all(|l| l.contains("now req~pay.time.hours~2")), "{out}");
    assert!(r.ok(&["show", "weeklyHours"]).contains("STALE: now req~pay.time.hours~2"));
    write(&r.0, "src/x.ts", "// [impl->req~pay.gone~1]\nexport function x() {}\n");
    assert!(r.run(&["req", "check"]).0.contains("req~pay.gone, which doesn't exist"));
}

// [test->req~grepum.req.validity~1]
#[test]
fn revisions_may_not_overlap() {
    let r = setup("validity");
    r.ok(&["req", "check"]);
    r.edit("requirements/overtime.md", "- Valid: ..2025-12-31", "- Valid: ..2026-01-01");
    let (out, _, code) = r.run(&["req", "check"]);
    assert!(code == 1 && out.contains("overlap") && out.contains("premium~1 and req~pay.overtime.premium~2"), "{out}");
    r.edit("requirements/overtime.md", "`req~pay.overtime.premium~1`", "`req~pay.overtime.premium~2`");
    assert!(r.run(&["req", "check"]).0.contains("already defined"));
}

// [test->req~grepum.req.impact~1]
#[test]
fn impact_follows_dependencies() {
    let r = setup("impact");
    let out = r.ok(&["req", "impact", "pay.time.hours"]);
    for want in ["weeklyHours", "  <- req~pay.overtime.premium~1", "  <- req~pay.overtime.premium~2", "    <- req~pay.payslip.overtime~1", "3 dependent requirement(s)"] {
        assert!(out.contains(want), "{want} in:\n{out}");
    }
    let (_, err, code) = r.run(&["req", "impact", "pay.hours"]);
    assert!(code == 1 && err.contains("req~pay.time.hours~1"), "{err}");
}

// [test->req~grepum.req.isolation~1]
#[test]
fn code_queries_ignore_markdown() {
    let r = setup("isolation");
    let code = |r: &Repo| {
        let v: String = r.ok(&["export"]);
        let v: serde_json::Value = serde_json::from_str(&v).unwrap();
        (v["defs"].clone(), v["edges"].clone(), v["files"].clone(), r.ok(&["find", "premium"]), r.ok(&["callers", "weeklyHours"]))
    };
    let with = code(&r);
    assert_eq!(with.0.as_array().unwrap().len(), 2);
    // Without code matches, `find` says where the word does occur.
    assert_eq!(r.ok(&["find", "contractual"]).trim(), "no code matches; 1 requirement(s) do: grepum req find contractual");
    std::fs::remove_dir_all(r.0.join("requirements")).unwrap();
    std::fs::remove_dir_all(r.0.join("docs")).unwrap();
    assert_eq!(with, code(&r));
    assert!(r.ok(&["req", "find", "premium"]).contains("grepum req guide"));
}

// [test->req~grepum.req.fences~1]
#[test]
fn documents_are_searched_apart_from_requirements() {
    let r = setup("docs");
    write(&r.0, "docs/howto.md", "# How to\n\n```markdown\n## Sample\n`req~pay.sample~1`\n\nThe engine SHALL pilot.\n```\n");
    let out = r.ok(&["doc", "find", "pilot", "phase"]);
    assert!(out.starts_with("doc Rollout > Phase 2  docs/plan.md:3-5"), "{out}");
    assert!(!r.ok(&["req", "list"]).contains("sample"));
    assert!(!r.ok(&["doc", "find", "contractual"]).contains("requirements/"));
    assert!(r.ok(&["outline", "docs/plan.md"]).contains("Phase 2"));
    assert!(r.ok(&["--json", "outline", "docs/plan.md"]).contains("\"title\": \"Phase 2\""));
}

#[test]
fn diff_log_and_summary_know_requirements() {
    let r = setup("history");
    r.edit("requirements/overtime.md", "25% premium", "30% premium");
    let out = r.ok(&["diff", "HEAD"]);
    assert!(out.contains("~ req       req~pay.overtime.premium~2"), "{out}");
    git(&r.0, &["commit", "-qam", "raise premium"]);
    let log = r.ok(&["log", "req~pay.overtime.premium"]);
    assert!(log.lines().next().unwrap().contains("modified  req    pay.overtime.premium"), "{log}");
    assert!(r.ok(&["summary"]).contains("requirements: 4, 0 not fully covered; areas: pay.overtime (2)"));
}

#[test]
fn guide_example_is_a_valid_requirement() {
    let r = setup("guide");
    let guide = r.ok(&["req", "guide"]);
    let example: String =
        guide.lines().skip_while(|l| !l.starts_with("    ## Overtime premium")).take_while(|l| !l.starts_with("A heading")).map(|l| format!("{}\n", l.strip_prefix("    ").unwrap_or(l))).collect();
    write(&r.0, "guide/example.md", &example);
    write(&r.0, "guide/cases/overtime-2026.csv", "");
    let (out, _, _) = r.run(&["req", "check", "payroll.overtime"]);
    // Only its links are missing: this repository has no such code or dependency.
    assert!(!out.contains("format") && !out.contains("missing-file") && out.contains("no impl, no test"), "{out}");
}

// [test->req~grepum.cache.clear~1]
#[test]
fn clear_covers_every_worktree() {
    let r = setup("clear");
    let wt = Repo(r.0.with_extension("wt"));
    let _ = std::fs::remove_dir_all(&wt.0);
    git(&r.0, &["worktree", "add", "-q", wt.0.to_str().unwrap()]);
    write(&wt.0, "src/new.ts", "export function added() {}\n");
    assert!(wt.ok(&["find", "added"]).contains("added"));
    let private = std::fs::read_dir(r.0.join(".git/worktrees")).unwrap().next().unwrap().unwrap().path().join("grepum");
    assert!(private.exists());
    r.ok(&["clear"]);
    assert!(!private.exists() && !r.0.join(".git/grepum").exists());
}

// [test->req~grepum.cache.bounded~1]
#[test]
fn old_graphs_are_dropped() {
    let r = setup("bounded");
    for i in 0..53 {
        write(&r.0, "src/n.ts", &format!("export function n{i}() {{}}\n"));
        git(&r.0, &["add", "-A"]);
        git(&r.0, &["commit", "-qm", "n"]);
        r.ok(&["index", "-q"]);
    }
    let version = std::fs::read_dir(r.0.join(".git/grepum")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(std::fs::read_dir(version.join("trees")).unwrap().count(), 50);
    assert!(r.ok(&["--rev", "HEAD~52", "find", "n0"]).contains("n0"), "a dropped graph is rebuilt");
}
