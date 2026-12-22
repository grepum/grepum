//! Requirements that a project keeps as data: JSON files its program reads too.
//!
//! `grepum.json` at the top of the repository says where they are and which
//! fields make up a requirement:
//!
//! ```json
//! { "requirements": [{
//!     "files": "src/rules/**/*.json",
//!     "id": "pay.{key}",
//!     "revision": "version",
//!     "sentence": ["WHEN {condition}, the engine SHALL {action}.", "The engine SHALL {action}."]
//! }] }
//! ```
//!
//! A value is the name of a field, or text with `{field}` in it. The rules
//! become the same [`DocFacts`] a Markdown file gives, and take the same
//! checks, so nothing after this module knows the difference. How a file reads
//! depends on `grepum.json`, so unlike Markdown it isn't cached by blob: it's
//! read when a tree's graph is built, like the configs in `lang::is_project_file`.

use super::{id, markdown};
use crate::extract::{fingerprint, normalize};
use crate::facts::*;
use serde::Deserialize;
use serde_json::{value::RawValue, Value};
use std::collections::BTreeMap;

pub const CONFIG: &str = "grepum.json";

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct File {
    requirements: Vec<Mapping>,
}

#[derive(Deserialize)]
#[serde(untagged, expecting = "expected a string or a list of strings")]
enum Texts {
    One(String),
    Many(Vec<String>),
}

impl Texts {
    fn all(&self) -> &[String] {
        match self {
            Texts::One(s) => std::slice::from_ref(s),
            Texts::Many(v) => v,
        }
    }
}

/// Where a set of rules is, and what their fields mean.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    /// Path patterns: `*` within a folder, `**` across folders.
    files: Texts,
    /// Field that holds the rules, when the file is more than one rule or a list.
    rules: Option<String>,
    id: Option<String>,
    revision: Option<String>,
    title: Option<String>,
    /// The first one whose fields a rule has is used.
    sentence: Option<Texts>,
    // Only read when mapped: a project's own `status` may mean something else.
    valid: Option<String>,
    source: Option<String>,
    depends: Option<String>,
    needs: Option<String>,
    cases: Option<String>,
    status: Option<String>,
    reviewed: Option<String>,
}

#[derive(Default)]
pub struct Config {
    mappings: Vec<Mapping>,
    /// Mistakes in `grepum.json`, by line.
    problems: Vec<(u32, String)>,
}

impl Config {
    pub fn parse(raw: &[u8]) -> Config {
        match serde_json::from_slice::<File>(&normalize(raw)) {
            Ok(f) => Config { mappings: f.requirements, problems: vec![] },
            Err(e) => Config { mappings: vec![], problems: vec![(e.line().max(1) as u32, format!("can't read {CONFIG}: {e}"))] },
        }
    }

    /// Whether `path` holds requirements.
    pub fn matches(&self, path: &str) -> bool {
        self.mapping(path).is_some()
    }

    fn mapping(&self, path: &str) -> Option<&Mapping> {
        self.mappings.iter().find(|m| m.files.all().iter().any(|p| glob(p.trim_start_matches("./").as_bytes(), path.as_bytes())))
    }

    /// What's wrong with `grepum.json` itself, given the rule files it found.
    pub fn facts(&self, found: &[&str]) -> FileFacts {
        let mut problems: Vec<_> = self.problems.iter().map(|(l, m)| (*l, None, m.clone())).collect();
        for p in self.mappings.iter().flat_map(|m| m.files.all()) {
            if !found.iter().any(|f| glob(p.trim_start_matches("./").as_bytes(), f.as_bytes())) {
                problems.push((1, None, format!("`files: {p}` matches no file of the repository")));
            }
        }
        facts(DocFacts { problems, ..Default::default() })
    }

    // [impl->req~grepum.req.json~1]
    /// The requirements in a file this configuration matches.
    pub fn read(&self, path: &str, raw: &[u8]) -> FileFacts {
        let mut doc = DocFacts::default();
        let raw = normalize(raw);
        let text = String::from_utf8_lossy(&raw);
        if let Some(m) = self.mapping(path) {
            match rules(&text, m.rules.as_deref()) {
                Ok(found) => found.iter().for_each(|r| m.rule(r, &mut doc)),
                Err((line, msg)) => doc.problems.push((line, None, msg)),
            }
        }
        facts(doc)
    }
}

fn facts(doc: DocFacts) -> FileFacts {
    FileFacts {
        lang: Lang::Markdown, // read by `spec`, like every document
        defs: vec![],
        refs: vec![],
        imports: vec![],
        bindings: vec![],
        exports: vec![],
        lines: 0,
        tags: vec![],
        doc: Some(doc),
    }
}

/// One rule as written, and where.
struct Rule<'a> {
    text: &'a str,
    line: u32,
    end_line: u32,
    value: Value,
}

impl Rule<'_> {
    /// The line of the first field a template names, for messages and links.
    fn line_of(&self, template: &str) -> u32 {
        let field = placeholders(template).next().unwrap_or(template);
        let key = format!("\"{}\"", field.rsplit('.').next().unwrap_or(field));
        self.line + self.text.find(&key).map_or(0, |i| newlines(&self.text[..i]))
    }
}

fn newlines(s: &str) -> u32 {
    s.bytes().filter(|b| *b == b'\n').count() as u32
}

/// The rules of a file: the file itself, the elements of its list, or those
/// of the list or object in the field `at`.
fn rules<'a>(text: &'a str, at: Option<&str>) -> Result<Vec<Rule<'a>>, (u32, String)> {
    let bad = |e: serde_json::Error| (e.line().max(1) as u32, format!("not valid JSON: {e}"));
    let mut raw: &'a RawValue = serde_json::from_str(text).map_err(bad)?;
    for field in at.iter().flat_map(|a| a.split('.')) {
        let missing = || (1, format!("no field `{field}` (`rules` in {CONFIG})"));
        let mut fields: BTreeMap<String, &'a RawValue> = serde_json::from_str(raw.get()).map_err(|_| missing())?;
        raw = fields.remove(field).ok_or_else(missing)?;
    }
    let of = |raw: &'a RawValue| {
        // `raw` is a piece of `text`, so its address tells where it is.
        let start = raw.get().as_ptr() as usize - text.as_ptr() as usize;
        let line = newlines(&text[..start]) + 1;
        let value = serde_json::from_str(raw.get()).unwrap_or(Value::Null);
        Rule { text: raw.get(), line, end_line: line + newlines(raw.get()), value }
    };
    let inner = |e: serde_json::Error| (1, e.to_string());
    if raw.get().starts_with('[') {
        let list: Vec<&'a RawValue> = serde_json::from_str(raw.get()).map_err(inner)?;
        return Ok(list.into_iter().map(of).collect());
    }
    if at.is_none() {
        return Ok(vec![of(raw)]);
    }
    // An object of rules: the name each one has there is its field `$key`.
    let named: BTreeMap<String, &'a RawValue> = serde_json::from_str(raw.get()).map_err(|_| (1, "`rules` is neither a list nor an object".to_string()))?;
    let mut out: Vec<Rule> = named
        .into_iter()
        .map(|(key, raw)| {
            let mut r = of(raw);
            if let Value::Object(o) = &mut r.value {
                o.insert("$key".into(), Value::String(key));
            }
            r
        })
        .collect();
    out.sort_by_key(|r| r.line);
    Ok(out)
}

impl Mapping {
    fn rule(&self, rule: &Rule, doc: &mut DocFacts) {
        let one = |template: &str| fill(template, &rule.value, Missing::Fail).map(|v| v.join(", "));
        let id_at = self.id.as_deref().unwrap_or("id");
        let rev_at = self.revision.as_deref().unwrap_or("revision");
        let named = one(id_at).and_then(|name| {
            let name = name.strip_prefix(id::PREFIX).unwrap_or(&name).to_string();
            Ok(if name.contains('~') { name } else { format!("{name}~{}", one(rev_at)?) })
        });
        let (name, rev) = match named {
            Ok(text) => match id::parse_exact(&format!("{}{text}", id::PREFIX), rule.line) {
                Some(ReqRef { name, rev: Some(rev), .. }) => (name, rev),
                _ => {
                    let msg = format!("malformed id `{text}`; it has to give `area.topic.rule~1` (letters, digits, `.`, `-`, `_`, then a revision number)");
                    return doc.problems.push((rule.line_of(id_at), None, msg));
                }
            },
            Err(field) => return doc.problems.push((rule.line, None, format!("rule without the field `{field}`, needed for its id"))),
        };

        let mut req = Req::new(name.clone(), rev, fingerprint(rule.text.as_bytes()));
        let problems = &mut doc.problems;
        let mut problem = |line: u32, msg: String| problems.push((line, Some(name.clone()), msg));

        let default = Texts::One("sentence".into());
        let templates = self.sentence.as_ref().unwrap_or(&default).all();
        let filled: Vec<Result<String, String>> = templates.iter().map(|t| one(t)).collect();
        match filled.iter().position(Result::is_ok) {
            Some(k) => {
                req.statement = filled[k].clone().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
                if let Some(msg) = markdown::ears_problem(&req.statement) {
                    problem(rule.line_of(&templates[k]), msg.into());
                }
            }
            None => {
                let missing: Vec<String> = filled.into_iter().filter_map(Result::err).map(|f| format!("`{f}`")).collect();
                problem(rule.line, format!("can't build the sentence: no field {}", missing.join(" or ")));
            }
        }

        // The fields Markdown has, checked by the same code.
        for (key, template) in [
            ("valid", &self.valid),
            ("source", &self.source),
            ("depends", &self.depends),
            ("needs", &self.needs),
            ("cases", &self.cases),
            ("status", &self.status),
            ("reviewed", &self.reviewed),
        ] {
            let Some(t) = template else { continue };
            let missing = match key {
                "valid" => Missing::Empty, // `{from}..{to}` with one side open
                "depends" | "cases" | "source" | "reviewed" => Missing::Each,
                _ => Missing::Fail,
            };
            let Ok(mut values) = fill(t, &rule.value, missing) else { continue };
            if key == "depends" {
                values.iter_mut().filter(|v| !v.starts_with(id::PREFIX)).for_each(|v| v.insert_str(0, id::PREFIX));
            }
            // One review per value; the other fields take a list.
            let values = if key == "reviewed" { values } else { vec![values.join(", ")] };
            for value in values.iter().filter(|v| *v != "..") {
                markdown::set_field(&mut req, key, value, rule.line_of(t), &mut problem);
            }
        }

        let title = one(self.title.as_deref().unwrap_or("title")).unwrap_or(name);
        doc.sections.push(Section {
            slug: String::new(),
            title,
            parents: vec![],
            level: 1,
            line: rule.line,
            own_end: rule.end_line,
            end_line: rule.end_line,
            req: Some(req),
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Missing {
    /// No text without all fields; several values of one field are joined.
    Fail,
    Empty,
    /// Like `Fail`, but one text per value.
    Each,
}

/// The fields in a template: `a` and `b.c` in `{a} of {b.c}`.
fn placeholders(template: &str) -> impl Iterator<Item = &str> {
    template.split('{').skip(1).filter_map(|p| Some(p.split_once('}')?.0.trim()))
}

/// A template with a rule's values; `Err` names a field the rule doesn't have.
fn fill(template: &str, rule: &Value, missing: Missing) -> Result<Vec<String>, String> {
    if !template.contains('{') {
        let found = values(rule, template);
        return if found.is_empty() { Err(template.to_string()) } else { Ok(found) };
    }
    let fields: Vec<Vec<String>> = placeholders(template).map(|p| values(rule, p)).collect();
    if let Some(p) = placeholders(template).zip(&fields).find(|(_, v)| v.is_empty() && missing != Missing::Empty) {
        return Err(p.0.to_string());
    }
    // `{laws.name} {laws.section}`: fields of the same list element belong together.
    if let (Missing::Each, Value::Object(o)) = (missing, rule) {
        let list = placeholders(template).find_map(|p| {
            let (first, _) = p.split_once('.').filter(|_| !o.contains_key(p))?;
            Some((first, o.get(first)?.as_array()?))
        });
        if let Some((first, elements)) = list {
            let mut out = vec![];
            for e in elements {
                let mut one = o.clone();
                one.insert(first.to_string(), e.clone());
                // An element may lack a field that others have.
                let texts = fill(template, &Value::Object(one.clone()), missing).or_else(|_| fill(template, &Value::Object(one), Missing::Empty))?;
                out.extend(texts.iter().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")));
            }
            return Ok(out);
        }
    }
    let count = if missing == Missing::Each { fields.iter().map(Vec::len).max().unwrap_or(1) } else { 1 };
    let texts = (0..count).map(|n| {
        let mut parts = template.split('{');
        let mut out = parts.next().unwrap_or_default().to_string();
        for (part, found) in parts.filter_map(|p| p.split_once('}')).zip(&fields) {
            let value = match missing {
                Missing::Each => found[n.min(found.len() - 1)].clone(),
                _ => found.join(", "),
            };
            // A field written as its own sentence doesn't end the one it's put in.
            out.push_str(if part.1.is_empty() { &value } else { value.trim_end_matches('.') });
            out.push_str(part.1);
        }
        out
    });
    Ok(texts.collect())
}

/// The texts at `a.b`; a list on the way gives one for each element.
fn values(v: &Value, path: &str) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().flat_map(|x| values(x, path)).collect(),
        Value::Object(_) if path.is_empty() => vec![],
        Value::Object(o) => match (o.get(path), path.split_once('.')) {
            (Some(x), _) => values(x, ""),
            (None, Some((first, rest))) => o.get(first).map(|x| values(x, rest)).unwrap_or_default(),
            _ => vec![],
        },
        Value::Null => vec![],
        _ if !path.is_empty() => vec![],
        Value::String(s) => Some(s.trim()).filter(|s| !s.is_empty()).map(str::to_string).into_iter().collect(),
        other => vec![other.to_string()],
    }
}

/// `*` matches within a folder, `**` across folders (`a/**/b` also `a/b`), `?` one character.
fn glob(p: &[u8], s: &[u8]) -> bool {
    match p {
        [] => s.is_empty(),
        [b'*', b'*', b'/', rest @ ..] => glob(rest, s) || s.iter().enumerate().any(|(i, b)| *b == b'/' && glob(rest, &s[i + 1..])),
        [b'*', b'*', rest @ ..] => (0..=s.len()).any(|i| glob(rest, &s[i..])),
        [b'*', rest @ ..] => {
            let folder = s.iter().position(|b| *b == b'/').unwrap_or(s.len());
            (0..=folder).any(|i| glob(rest, &s[i..]))
        }
        [b'?', rest @ ..] => s.first().is_some_and(|b| *b != b'/') && glob(rest, &s[1..]),
        [c, rest @ ..] => s.first() == Some(c) && glob(rest, &s[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn globs() {
        let is = |p: &str, s: &str| glob(p.as_bytes(), s.as_bytes());
        assert!(is("rules/*.json", "rules/a.json") && !is("rules/*.json", "rules/x/a.json"));
        assert!(is("rules/**/*.json", "rules/a.json") && is("rules/**/*.json", "rules/x/y/a.json"));
        assert!(is("**/*.rule.json", "a.rule.json") && is("**/*.rule.json", "x/a.rule.json") && !is("**/*.rule.json", "x/a.json"));
        assert!(is("r/**", "r/x/a.json") && is("a?.json", "ab.json") && !is("a?.json", "a/.json"));
    }

    #[test]
    fn templates() {
        let rule = json!({"a": "Hours exceed 40.", "n": 3, "law": [{"t": "A", "s": 7}, {"t": "B"}], "x.y": "dotted", "empty": " "});
        let f = |t: &str, m| fill(t, &rule, m);
        assert_eq!(f("WHEN {a}, pay {n}.", Missing::Fail).unwrap(), ["WHEN Hours exceed 40, pay 3."]);
        assert_eq!(f("a", Missing::Fail).unwrap(), ["Hours exceed 40."]);
        assert_eq!(f("{law.t}", Missing::Fail).unwrap(), ["A, B"]);
        assert_eq!(f("pay.{law.t}~{n}", Missing::Each).unwrap(), ["pay.A~3", "pay.B~3"]);
        assert_eq!(f("{law.t} {law.s}", Missing::Each).unwrap(), ["A 7", "B"]);
        assert_eq!(f("{n}..{to}", Missing::Empty).unwrap(), ["3.."]);
        assert_eq!(f("x.y", Missing::Fail).unwrap(), ["dotted"]);
        assert_eq!(f("{a} {empty}", Missing::Fail).unwrap_err(), "empty");
    }
}
