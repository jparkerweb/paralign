//! What counts as an important difference between two lines of text.

use crate::align::AlignOpts;
use crate::doc::{Eol, Line};
use regex::Regex;

#[derive(Clone, Debug)]
pub struct TextRules {
    pub align: AlignOpts,
    pub ignore_case: bool,
    pub ignore_leading: bool,
    pub ignore_trailing: bool,
    pub ignore_inner: bool,
    pub compare_endings: bool,
    pub one_sided_matter: bool,
    /// Text matching this pattern is unimportant, for example comments or dates.
    pub pattern: String,
    pub regex: Option<Regex>,
}

impl Default for TextRules {
    fn default() -> Self {
        Self {
            align: AlignOpts::default(),
            ignore_case: false,
            ignore_leading: false,
            ignore_trailing: true,
            ignore_inner: false,
            compare_endings: false,
            one_sided_matter: true,
            pattern: String::new(),
            regex: None,
        }
    }
}

impl TextRules {
    /// Turns the typed pattern into a working one. False when it isn't valid.
    pub fn compile(&mut self) -> bool {
        self.regex = None;
        if self.pattern.is_empty() {
            return true;
        }
        self.regex = Regex::new(&self.pattern).ok();
        self.regex.is_some()
    }

    /// The part of a line that matters. Lines with equal keys differ only in minor ways.
    pub fn key(&self, l: &Line) -> String {
        let mut s: std::borrow::Cow<str> = l.text.as_str().into();
        if let Some(r) = &self.regex {
            s = r.replace_all(&s, "").into_owned().into();
        }
        let lead = s.len() - s.trim_start().len();
        let (head, body) = s.split_at(lead);
        let mid = body.trim_end();
        let tail = &body[mid.len()..];
        let mut out = String::with_capacity(s.len() + 2);
        if !self.ignore_leading {
            out.push_str(head);
        }
        if self.ignore_inner {
            for (i, w) in mid.split_whitespace().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(w);
            }
        } else {
            out.push_str(mid);
        }
        if !self.ignore_trailing {
            out.push_str(tail);
        }
        if self.ignore_case {
            out = out.to_lowercase();
        }
        if self.compare_endings {
            out.push_str(match l.eol {
                Eol::None => "",
                Eol::Lf => "\u{1}n",
                Eol::CrLf => "\u{1}rn",
                Eol::Cr => "\u{1}r",
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: &str) -> Line {
        Line { text: t.into(), eol: Eol::Lf }
    }

    #[test]
    fn unimportant_text_is_removed() {
        let mut r = TextRules { pattern: "//.*".into(), ..Default::default() };
        assert!(r.compile());
        assert_eq!(r.key(&line("x = 1; // one")), r.key(&line("x = 1; // two")));
        r.pattern = "(".into();
        assert!(!r.compile());
    }

    #[test]
    fn whitespace_and_case() {
        let r = TextRules { ignore_case: true, ignore_inner: true, ignore_leading: true, ..Default::default() };
        assert_eq!(r.key(&line("  Big   Cat ")), r.key(&line("big cat")));
        let d = TextRules::default();
        assert_ne!(d.key(&line("  a")), d.key(&line("a")));
        assert_eq!(d.key(&line("a  ")), d.key(&line("a")));
    }
}
