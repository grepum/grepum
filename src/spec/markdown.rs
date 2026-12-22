//! Reads a Markdown file: its sections, and the requirements among them.
//!
//! A requirement is a heading followed by an id on a line of its own, then
//! one EARS sentence and optional fields:
//!
//! ```text
//! ## Overtime premium
//! `req~payroll.overtime.premium~2`
//!
//! WHEN weekly hours exceed the contractual threshold, the payroll engine
//! SHALL pay the premium on the excess hours.
//!
//! - Valid: 2026-01-01..
//! - Source: Collective agreement, section 7
//! - Depends: req~payroll.time.weekly-hours~1
//! ```
//!
//! Lines are enough to read this; there is no Markdown parser. Fenced code
//! and front matter are skipped, so documentation can show the format.

use super::id;
use crate::extract::fingerprint;
use crate::facts::*;

const FIELDS: &[&str] = &["valid", "source", "depends", "needs", "cases", "status", "reviewed"];

pub fn extract(raw: &[u8]) -> FileFacts {
    let text = String::from_utf8_lossy(raw);
    let lines: Vec<&str> = text.lines().collect();
    let doc = read(&lines);
    let defs = doc
        .sections
        .iter()
        .filter_map(|s| {
            let r = s.req.as_ref()?;
            Some(Def {
                name: r.name.clone(),
                kind: DefKind::Requirement,
                line: s.line,
                end_line: s.end_line,
                parent: None,
                owner: None,
                ret: None,
                decl: false,
                attrs: vec![],
                body: r.body,
            })
        })
        .collect();
    FileFacts {
        lang: Lang::Markdown,
        defs,
        refs: vec![],
        imports: vec![],
        bindings: vec![],
        exports: vec![],
        lines: lines.len() as u32,
        tags: vec![],
        doc: Some(doc),
    }
}

// [impl->req~grepum.req.fences~1]
/// Which lines are prose: not front matter, not fenced or indented code.
fn prose(lines: &[&str]) -> Vec<bool> {
    let mut out = vec![true; lines.len()];
    let mut i = 0;
    if lines.first().is_some_and(|l| l.trim_end() == "---") {
        if let Some(end) = lines[1..].iter().position(|l| l.trim_end() == "---") {
            i = end + 2;
            out[..i].fill(false);
        }
    }
    let mut fence: Option<(u8, usize)> = None;
    for (n, l) in lines.iter().enumerate().skip(i) {
        let t = l.trim_start();
        let c = t.bytes().next().unwrap_or(0);
        let run = t.bytes().take_while(|b| *b == c).count();
        let is_fence = matches!(c, b'`' | b'~') && run >= 3;
        match fence {
            Some((f, len)) => {
                out[n] = false;
                if is_fence && c == f && run >= len && t[run..].trim().is_empty() {
                    fence = None;
                }
            }
            // An inline ```code``` span on one line isn't a fence.
            None if is_fence && !(c == b'`' && t[run..].contains('`')) => {
                out[n] = false;
                fence = Some((c, run));
            }
            // Four spaces after a blank line (or more of the same) is a code block.
            None if l.starts_with("    ") || l.starts_with('\t') => {
                out[n] = n > 0 && !lines[n - 1].trim().is_empty() && out[n - 1];
            }
            None => {}
        }
    }
    out
}

/// Level and text of an ATX heading.
fn heading(line: &str) -> Option<(u8, String)> {
    let t = line.trim_end();
    let level = t.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&level) || !t[level..].starts_with([' ', '\t']) {
        return None;
    }
    let text = t[level..].trim();
    let bare = text.trim_end_matches('#');
    let text = if bare.is_empty() || bare.ends_with(' ') { bare.trim_end() } else { text };
    Some((level as u8, text.to_string()))
}

/// GitHub's anchor for a heading (without the `-1` suffix of repeats).
pub fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// A line that is an id and nothing else (backticks allowed).
fn id_line(line: &str) -> Option<&str> {
    let t = line.trim().trim_matches('`').trim();
    (t.starts_with(id::PREFIX) && !t.contains(char::is_whitespace)).then_some(t)
}

fn read(lines: &[&str]) -> DocFacts {
    let prose = prose(lines);
    let mut doc = DocFacts::default();
    // Text above the first heading is a section of its own, titled by the file.
    let first_heading = (0..lines.len()).find(|i| prose[*i] && heading(lines[*i]).is_some()).unwrap_or(lines.len());
    if let Some(start) = (0..first_heading).find(|i| prose[*i] && !lines[*i].trim().is_empty()) {
        doc.sections.push(Section {
            title: String::new(),
            parents: vec![],
            level: 0,
            slug: String::new(),
            line: start as u32 + 1,
            own_end: first_heading as u32,
            end_line: first_heading as u32,
            req: None,
        });
    }
    let mut open: Vec<usize> = vec![]; // enclosing sections, by level
    let mut in_req: Option<u8> = None; // level of the requirement we're inside
    let mut id_lines: Vec<usize> = vec![];
    for i in first_heading..lines.len() {
        let Some((level, title)) = heading(lines[i]).filter(|_| prose[i]) else { continue };
        let below = (i + 1..lines.len()).find(|j| !lines[*j].trim().is_empty()).filter(|j| prose[*j] && id_line(lines[*j]).is_some());
        // Subheadings without an id are part of their requirement.
        if in_req.is_some_and(|l| level > l) && below.is_none() {
            continue;
        }
        if let Some(prev) = doc.sections.last_mut() {
            prev.own_end = i as u32;
        }
        while let Some(o) = open.pop_if(|o| doc.sections[*o].level >= level) {
            doc.sections[o].end_line = i as u32;
        }
        in_req = below.map(|_| level);
        id_lines.extend(below);
        doc.sections.push(Section {
            slug: slug(&title),
            title,
            parents: open.iter().map(|o| doc.sections[*o].title.clone()).collect(),
            level,
            line: i as u32 + 1,
            own_end: lines.len() as u32,
            end_line: lines.len() as u32,
            req: None,
        });
        open.push(doc.sections.len() - 1);
    }
    // Trailing blank lines belong to nobody.
    for s in &mut doc.sections {
        for end in [&mut s.own_end, &mut s.end_line] {
            while *end > s.line && lines[*end as usize - 1].trim().is_empty() {
                *end -= 1;
            }
        }
    }
    for s in 0..doc.sections.len() {
        let (from, to) = (doc.sections[s].line as usize, doc.sections[s].own_end as usize);
        let id_at = id_lines.iter().copied().find(|l| (from..to).contains(l));
        let mut fields = 0..0;
        if let Some(at) = id_at {
            let (req, used) = requirement(lines, &prose, at, from, to, &mut doc.problems);
            fields = used;
            doc.sections[s].req = req;
        }
        for i in from.saturating_sub(1)..to {
            if !prose[i] || Some(i) == id_at {
                continue;
            }
            if id_line(lines[i]).is_some() {
                let msg = "an id on its own line must directly follow a heading; give this requirement its own heading";
                doc.problems.push((i as u32 + 1, None, msg.into()));
                continue;
            }
            // Ids in the fields that are dependencies aren't mentions.
            let deps = doc.sections[s].req.as_ref().filter(|_| fields.contains(&i)).map(|r| r.depends.as_slice()).unwrap_or_default();
            let found = id::find_all(lines[i], i as u32 + 1).into_iter();
            doc.mentions.extend(found.filter(|r| !deps.iter().any(|d| d.name == r.name && d.rev == r.rev)).map(|r| (s as u32, r)));
            doc.links.extend(links(lines[i]).into_iter().map(|l| (s as u32, l, i as u32 + 1)));
        }
    }
    doc
}

/// A known field of a requirement and its value.
fn field(line: &str) -> Option<(String, String)> {
    key_value(line).filter(|(k, _)| FIELDS.contains(&k.as_str()))
}

/// `Name: value`, written plainly, as a list item, or in bold.
fn key_value(line: &str) -> Option<(String, String)> {
    let t = line.trim_start();
    let t = t.strip_prefix("- ").or(t.strip_prefix("* ")).unwrap_or(t).trim_start();
    let (key, value) = t.split_once(':')?;
    let key = key.trim_matches('*').to_ascii_lowercase();
    Some((key, value.trim_start_matches('*').trim().to_string()))
}

/// The field a word misspells: one letter wrong, missing or extra, or two swapped.
fn similar_field(key: &str) -> Option<&'static str> {
    // Words of their own, which a note may start with.
    if ["case", "causes", "states"].contains(&key) {
        return None;
    }
    FIELDS.iter().copied().find(|f| {
        let (a, b) = (key.as_bytes(), f.as_bytes());
        let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let (a, b) = (&a[start..], &b[start..]);
        let end = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
        let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);
        a.len().max(b.len()) == 1 || (a.len() == 2 && b.len() == 2 && a[0] == b[1] && a[1] == b[0])
    })
}

// [impl->req~grepum.req.format~1]
/// The requirement whose id is on line `at`, with text up to `to`, and the lines its fields take.
fn requirement(
    lines: &[&str],
    prose: &[bool],
    at: usize,
    from: usize,
    to: usize,
    problems: &mut Vec<(u32, Option<String>, String)>,
) -> (Option<Req>, std::ops::Range<usize>) {
    let line = at as u32 + 1;
    let raw = id_line(lines[at]).unwrap_or_default();
    let Some(ReqRef { name, rev: Some(rev), .. }) = id::parse_exact(raw, line) else {
        problems.push((line, None, format!("malformed id {raw:?}; write `req~area.topic.rule~1` (letters, digits, `.`, `-`, `_`, then a revision number)")));
        return (None, 0..0);
    };
    let mut problem = |line: u32, msg: String| problems.push((line, Some(name.clone()), msg));
    let mut req = Req::new(name.clone(), rev, fingerprint(lines[from - 1..to].join("\n").as_bytes()));

    // Paragraphs, split into fields (with their continuation lines) and text.
    let mut fields: Vec<(usize, String, String)> = vec![];
    let mut typos: Vec<(usize, String)> = vec![];
    let mut paragraphs: Vec<String> = vec![];
    let (mut in_field, mut in_text) = (false, false);
    let mut used = to..at;
    for i in at + 1..to {
        let l = lines[i];
        if !prose[i] || l.trim().is_empty() || heading(l).is_some() || l.trim_start().starts_with('|') {
            (in_field, in_text) = (false, false);
            continue;
        }
        if let Some((k, v)) = field(l) {
            fields.push((i, k, v));
            (in_field, in_text) = (true, false);
        } else if let Some((k, _)) = key_value(l).filter(|(k, _)| !in_text && similar_field(k).is_some()) {
            typos.push((i, k));
            in_field = false;
        } else if in_field {
            let v = &mut fields.last_mut().unwrap().2;
            v.push(' ');
            v.push_str(l.trim());
        } else if in_text {
            let p = paragraphs.last_mut().unwrap();
            p.push(' ');
            p.push_str(l.trim());
        } else {
            paragraphs.push(l.trim().to_string());
            in_text = true;
        }
        if in_field {
            used = used.start.min(i)..i + 1;
        }
    }

    for (i, key) in typos {
        problem(i as u32 + 1, format!("no field `{key}`; did you mean `{}`?", similar_field(&key).unwrap_or_default()));
    }
    for (i, key, value) in fields {
        set_field(&mut req, &key, &value, i as u32 + 1, &mut problem);
    }

    let pick = paragraphs.iter().position(|p| has_word(p, "shall")).unwrap_or(0);
    req.statement = paragraphs.get(pick).cloned().unwrap_or_default();
    if req.statement.ends_with(':') {
        if let Some(list) = paragraphs.get(pick + 1) {
            req.statement = format!("{} {list}", req.statement);
        }
    }
    if let Some(msg) = ears_problem(&req.statement) {
        problem(line, msg.into());
    }
    (Some(req), used)
}

/// Read an optional field into `req`; `line` is where it's written. Requirements
/// in JSON (`spec::json`) come through here too.
pub(super) fn set_field(req: &mut Req, key: &str, value: &str, line: u32, problem: &mut dyn FnMut(u32, String)) {
    let v = value.trim().trim_matches('`').trim();
    let none = v.is_empty() || matches!(v.to_ascii_lowercase().as_str(), "none" | "-");
    match key {
        "source" if !none => req.source = Some(v.to_string()),
        "valid" if !none => match valid_range(v) {
            Some(r) => req.valid = r,
            None => problem(line, format!("can't read `Valid: {v}`; write `2026-01-01..`, `..2025-12-31` or `2026-01-01..2026-12-31`")),
        },
        "depends" if !none => {
            let ids = id::find_all(v, line);
            if ids.is_empty() {
                problem(line, format!("`Depends: {v}` names no requirement id (`req~name~1`)"));
            }
            req.depends.extend(ids);
        }
        "needs" => {
            req.needs.clear();
            for w in v.split([',', ' ']).filter(|w| !w.is_empty() && !none) {
                match w.to_ascii_lowercase().as_str() {
                    "impl" => req.needs.push(Coverage::Impl),
                    "test" => req.needs.push(Coverage::Test),
                    _ => problem(line, format!("`Needs: {w}` is unknown; use `impl`, `test` or `none`")),
                }
            }
        }
        "reviewed" if !none => match review(v) {
            Some(r) if r.rev > req.rev => problem(line, format!("`Reviewed: {v}` is for ~{}, but this is ~{}", r.rev, req.rev)),
            Some(r) => req.reviews.push(r),
            None => problem(line, format!("can't read `Reviewed: {v}`; write the revision, day and name or role: `~{}, 2026-12-01, Jane Doe`", req.rev)),
        },
        "cases" if !none => req.cases.extend(cases(v)),
        "status" => match v.to_ascii_lowercase().as_str() {
            "draft" => req.draft = true,
            "active" | "approved" | "" => {}
            _ => problem(line, format!("`Status: {v}` is unknown; use `draft` or leave it out")),
        },
        _ => {}
    }
}

fn has_word(s: &str, word: &str) -> bool {
    s.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case(word))
}

/// What keeps a sentence from being EARS:
/// `[WHILE <state>,] [WHEN <trigger>,] [IF <problem>, THEN] the <system> SHALL <response>`.
pub(super) fn ears_problem(s: &str) -> Option<&'static str> {
    if s.is_empty() {
        return Some("no text; write one sentence: `WHEN <trigger>, the <system> SHALL <response>.`");
    }
    if !has_word(s, "shall") {
        return Some("no SHALL; write the rule as `[WHILE <state>,] [WHEN <trigger>,] the <system> SHALL <response>.`");
    }
    let first = s.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or("");
    if first.eq_ignore_ascii_case("if") && !has_word(s, "then") {
        return Some("IF without THEN; write `IF <unwanted condition>, THEN the <system> SHALL <response>.`");
    }
    None
}

/// `[name](path)`, `path` and plain comma-separated paths.
fn cases(v: &str) -> Vec<String> {
    let linked = links(v);
    if !linked.is_empty() {
        return linked;
    }
    v.split([',', ' ']).map(|p| p.trim_matches('`')).filter(|p| !p.is_empty()).map(str::to_string).collect()
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
        && ("01"..="12").contains(&&s[5..7])
        && ("01"..="31").contains(&&s[8..10])
}

/// An ISO date as given on the command line.
pub fn parse_date(s: &str) -> Option<String> {
    is_date(s).then(|| s.to_string())
}

// [impl->req~grepum.req.review~1]
/// `~1, 2026-12-01, Jane Doe`: revision and day in any order, the rest is who.
fn review(v: &str) -> Option<Review> {
    let (mut rev, mut date, mut by) = (None, None, vec![]);
    for w in v.split_whitespace() {
        let bare = w.trim_matches(['(', ')', ',', '`']);
        match bare.strip_prefix('~').and_then(|r| r.parse().ok()) {
            Some(r) if rev.is_none() => rev = Some(r),
            _ if date.is_none() && is_date(bare) => date = Some(bare.to_string()),
            _ => by.push(w),
        }
    }
    let by = by.join(" ").trim_matches([',', ' ']).to_string();
    (!by.is_empty()).then_some(Review { rev: rev?, date: date?, by })
}

type Range = (Option<String>, Option<String>);

fn valid_range(v: &str) -> Option<Range> {
    let (a, b) = v.split_once("..")?;
    let side = |s: &str| match s.trim() {
        "" => Some(None),
        s => is_date(s).then(|| Some(s.to_string())),
    };
    let (a, b) = (side(a)?, side(b)?);
    match (&a, &b) {
        (None, None) => None,
        (Some(x), Some(y)) if x > y => None,
        _ => Some((a, b)),
    }
}

/// Relative link targets in a line (`[text](target)`).
fn links(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = line;
    while let Some(i) = rest.find("](") {
        rest = &rest[i + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = rest[..end].split_whitespace().next().unwrap_or("").trim_matches(['<', '>']);
        if !target.is_empty() && !target.contains("://") && !target.starts_with(['/', '#']) && !target.starts_with("mailto:") {
            out.push(target.to_string());
        }
        rest = &rest[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(s: &str) -> DocFacts {
        read(&s.lines().collect::<Vec<_>>())
    }

    const RULE: &str = "\
# Overtime

Intro, see [time](time.md#weekly).

## Premium
`req~pay.overtime.premium~2`

WHEN weekly hours exceed the threshold,
the engine SHALL pay the premium.

- Valid: 2026-01-01..
- **Source:** Agreement, section 7,
  second paragraph
- Depends: req~pay.time.hours~1
- Cases: [verified](cases/ot.csv)

### Example

| hours | pay |
|---|---|
| 45 | 25.00 |

## Rollout

Ships with req~pay.overtime.premium~2.
";

    #[test]
    fn reads_a_requirement() {
        let d = doc(RULE);
        assert_eq!(d.problems, []);
        assert_eq!(d.sections.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Overtime", "Premium", "Rollout"]);
        let s = &d.sections[1];
        assert_eq!((s.line, s.end_line, s.parents.clone()), (5, 21, vec!["Overtime".to_string()]));
        let r = s.req.as_ref().unwrap();
        assert_eq!(r.id(), "req~pay.overtime.premium~2");
        assert_eq!(r.statement, "WHEN weekly hours exceed the threshold, the engine SHALL pay the premium.");
        assert_eq!(r.valid, (Some("2026-01-01".into()), None));
        assert_eq!(r.source.as_deref(), Some("Agreement, section 7, second paragraph"));
        assert_eq!(r.depends.len(), 1);
        assert_eq!(r.cases, ["cases/ot.csv"]);
        assert_eq!(r.needs, [Coverage::Impl, Coverage::Test]);
        // The dependency isn't a mention; the prose below is.
        assert_eq!(d.mentions.iter().map(|(s, r)| (*s, r.name.as_str())).collect::<Vec<_>>(), [(2, "pay.overtime.premium")]);
        assert_eq!(d.links[0], (0, "time.md#weekly".into(), 3));
    }

    #[test]
    fn fields_may_be_plain_lines_or_nested_lists() {
        let d = doc("# A\nreq~a~1\n\nThe engine SHALL a.\n\nDepends:\n- req~b~1\n- req~c~2\nNeeds: none\nStatus: draft\n");
        let r = d.sections[0].req.as_ref().unwrap();
        assert_eq!(r.depends.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["b", "c"]);
        assert!(r.needs.is_empty() && r.draft);
        assert_eq!((d.problems.len(), d.mentions.len()), (0, 0));
    }

    #[test]
    fn fences_and_front_matter_are_not_requirements() {
        let d = doc("---\n# title: x\n---\n# Guide\n```markdown\n## Rule\nreq~a~1\n```\ntext\n\n    ## Rule\n    req~b~1\n");
        assert_eq!(d.sections.len(), 1);
        assert!(d.mentions.is_empty() && d.problems.is_empty());
    }

    #[test]
    fn reports_what_is_wrong() {
        let msg = |s: &str| doc(s).problems.into_iter().map(|p| p.2).collect::<Vec<_>>().join("|");
        assert!(msg("# A\nreq~a\n\nThe x SHALL y.").contains("malformed id"));
        assert!(msg("# A\nreq~a~1\n\nOvertime is paid.").contains("no SHALL"));
        assert!(msg("# A\nreq~a~1\n\nIF x, the y SHALL z.").contains("THEN"));
        assert!(msg("# A\nreq~a~1\n\nThe x SHALL y.\n\nValid: January").contains("Valid"));
        assert!(msg("# A\nreq~a~1\n\nThe x SHALL y.\n\nValid: 2026-02-01..2026-01-01").contains("Valid"));
        assert!(msg("# A\nreq~a~1\n\nThe x SHALL y.\n\nreq~b~1\n").contains("own heading"));
    }

    // [test->req~grepum.req.review~1]
    #[test]
    fn reviews() {
        let r = |v: &str| review(v).map(|r| (r.rev, r.date, r.by));
        let want = Some((1, "2026-12-01".to_string(), "Jane Doe, tax adviser".to_string()));
        assert_eq!(r("~1, 2026-12-01, Jane Doe, tax adviser"), want);
        assert_eq!(r("2026-12-01 Jane Doe, tax adviser (~1)"), want);
        for bad in ["2026-12-01 Jane Doe", "~1 Jane Doe", "~1, 2026-12-01", "~1, 2026-13-01, Jane"] {
            assert_eq!(r(bad), None, "{bad}");
        }
        let d = doc("# A\nreq~a~2\n\nThe x SHALL y.\n\n- Reviewed: ~1, 2026-01-01, A\n- Reviewed: ~2, 2026-02-01, B\n- Reviewed: ~3, 2026-03-01, C\n");
        assert_eq!(d.sections[0].req.as_ref().unwrap().review().map(|(r, now)| (r.by.as_str(), now)), Some(("B", true)));
        assert!(d.problems.len() == 1 && d.problems[0].2.contains("this is ~2"), "{:?}", d.problems);
    }

    // [test->req~grepum.req.format~1]
    #[test]
    fn misspelled_fields() {
        let bad = |l: &str| doc(&format!("# A\nreq~a~1\n\nThe x SHALL y.\n\n- Source: law\n{l}\n")).problems.len();
        for l in ["- Depnds: req~b~1", "Depedns: x", "- **Sources:** x", "- Valdi: 2026-01-01.."] {
            assert_eq!(bad(l), 1, "{l}");
        }
        for l in ["- Causes: x", "- Note: x", "  states: x", "- Rate: x"] {
            assert_eq!(bad(l), 0, "{l}");
        }
    }

    #[test]
    fn github_anchors() {
        assert_eq!(slug("Night & Sunday work (2026)"), "night--sunday-work-2026");
    }
}
