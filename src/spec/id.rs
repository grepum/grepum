//! Requirement ids as text: `req~<name>~<revision>`.

use crate::facts::ReqRef;

pub const PREFIX: &str = "req~";

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')
}

/// The id `s` starts with, and how many bytes it takes. The revision may be
/// missing (`rev: None`); a full stop ending a sentence isn't part of the name.
pub fn parse_prefix(s: &str, line: u32) -> Option<(ReqRef, usize)> {
    let rest = s.strip_prefix(PREFIX)?;
    let len = rest.bytes().take_while(|b| is_name_char(*b)).count();
    let name = rest[..len].trim_end_matches(['.', '-']);
    if name.is_empty() || !name.as_bytes()[0].is_ascii_alphanumeric() {
        return None;
    }
    let mut end = PREFIX.len() + name.len();
    let mut rev = None;
    if let Some(r) = s[end..].strip_prefix('~') {
        let digits = r.bytes().take_while(|b| b.is_ascii_digit()).count();
        if let Ok(n) = r[..digits].parse() {
            rev = Some(n);
            end += 1 + digits;
        }
    }
    Some((ReqRef { name: name.to_string(), rev, line }, end))
}

/// An id that is all of `s`.
pub fn parse_exact(s: &str, line: u32) -> Option<ReqRef> {
    parse_prefix(s, line).filter(|(_, n)| *n == s.len()).map(|(r, _)| r)
}

/// Every id in a line of text.
pub fn find_all(text: &str, line: u32) -> Vec<ReqRef> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = text[from..].find(PREFIX).map(|i| i + from) {
        let boundary = text[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        match parse_prefix(&text[i..], line).filter(|_| boundary) {
            Some((r, n)) => {
                out.push(r);
                from = i + n;
            }
            None => from = i + PREFIX.len(),
        }
    }
    out
}

/// A requirement as a user types it: `req~name~2`, `req~name` or `name`.
pub fn parse_query(s: &str) -> Option<ReqRef> {
    let s = s.trim();
    if s.starts_with(PREFIX) { parse_exact(s, 0) } else { parse_exact(&format!("{PREFIX}{s}"), 0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_in_text() {
        let ids = |s: &str| find_all(s, 1).into_iter().map(|r| (r.name, r.rev)).collect::<Vec<_>>();
        assert_eq!(ids("see req~pay.overtime~2, and `req~pay.night-shift~10`."), [("pay.overtime".into(), Some(2)), ("pay.night-shift".into(), Some(10))]);
        assert_eq!(ids("as in req~pay.overtime."), [("pay.overtime".into(), None)]);
        assert_eq!(ids("prereq~x~1 req~~1 req~"), []);
        assert!(parse_exact("req~a~1 b", 1).is_none());
        assert_eq!(parse_query("a.b").unwrap().rev, None);
        assert_eq!(parse_query("req~a.b~3").unwrap().rev, Some(3));
    }
}
