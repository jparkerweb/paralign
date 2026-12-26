//! A text file in memory: its lines, line endings and encoding, so saving keeps them.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Eol {
    None,
    Lf,
    CrLf,
    Cr,
}

impl Eol {
    fn text(self) -> &'static str {
        match self {
            Eol::None => "",
            Eol::Lf => "\n",
            Eol::CrLf => "\r\n",
            Eol::Cr => "\r",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Enc {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Latin1,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub text: String,
    pub eol: Eol,
}

#[derive(Clone, Debug)]
pub struct Doc {
    pub path: PathBuf,
    pub lines: Vec<Line>,
    pub enc: Enc,
    pub dirty: bool,
}

impl Default for Doc {
    fn default() -> Self {
        Self { path: PathBuf::new(), lines: Vec::new(), enc: Enc::Utf8, dirty: false }
    }
}

pub fn split_lines(s: &str) -> Vec<Line> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        let (eol, n) = match b[i] {
            b'\n' => (Eol::Lf, 1),
            b'\r' if b.get(i + 1) == Some(&b'\n') => (Eol::CrLf, 2),
            b'\r' => (Eol::Cr, 1),
            _ => {
                i += 1;
                continue;
            }
        };
        out.push(Line { text: s[start..i].to_owned(), eol });
        i += n;
        start = i;
    }
    if start < b.len() {
        out.push(Line { text: s[start..].to_owned(), eol: Eol::None });
    }
    out
}

fn decode(b: &[u8]) -> (String, Enc) {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>())
    };
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), Enc::Utf8Bom);
    }
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return (wide(rest, u16::from_le_bytes), Enc::Utf16Le);
    }
    if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        return (wide(rest, u16::from_be_bytes), Enc::Utf16Be);
    }
    match std::str::from_utf8(b) {
        Ok(s) => (s.to_owned(), Enc::Utf8),
        Err(_) => (b.iter().map(|&c| c as char).collect(), Enc::Latin1),
    }
}

impl Doc {
    pub fn load(path: &Path) -> std::io::Result<Doc> {
        let (text, enc) = decode(&std::fs::read(path)?);
        Ok(Doc { path: path.to_owned(), lines: split_lines(&text), enc, dirty: false })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(&l.text);
            s.push_str(l.eol.text());
        }
        match self.enc {
            Enc::Utf8 => s.into_bytes(),
            Enc::Utf8Bom => [&[0xEF, 0xBB, 0xBF], s.as_bytes()].concat(),
            Enc::Utf16Le => [0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
            Enc::Utf16Be => [0xFE, 0xFF].into_iter().chain(s.encode_utf16().flat_map(u16::to_be_bytes)).collect(),
            Enc::Latin1 => {
                if s.chars().all(|c| (c as u32) < 256) {
                    s.chars().map(|c| c as u8).collect()
                } else {
                    s.into_bytes()
                }
            }
        }
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        std::fs::write(&self.path, self.to_bytes())?;
        self.dirty = false;
        Ok(())
    }

    /// The line ending this file mostly uses, for lines added later.
    pub fn usual_eol(&self) -> Eol {
        self.lines.first().map(|l| l.eol).filter(|e| *e != Eol::None).unwrap_or(if cfg!(windows) { Eol::CrLf } else { Eol::Lf })
    }

    /// Only the last line may lack a line ending.
    pub fn fix_endings(&mut self) {
        let eol = self.usual_eol();
        let n = self.lines.len();
        for l in self.lines.iter_mut().take(n.saturating_sub(1)) {
            if l.eol == Eol::None {
                l.eol = eol;
            }
        }
    }

    pub fn about(&self) -> String {
        let enc = match self.enc {
            Enc::Utf8 => "UTF-8",
            Enc::Utf8Bom => "UTF-8 with marker",
            Enc::Utf16Le => "UTF-16",
            Enc::Utf16Be => "UTF-16 (big-endian)",
            Enc::Latin1 => "Western",
        };
        let eol = match self.usual_eol() {
            Eol::CrLf => "Windows lines",
            Eol::Cr => "old Mac lines",
            _ => "Unix lines",
        };
        format!("{} lines   {enc}   {eol}", self.lines.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_survive_a_round_trip() {
        let mut samples: Vec<Vec<u8>> = vec![
            b"a\r\nb\nc\rd".to_vec(),
            b"".to_vec(),
            b"end\n".to_vec(),
            vec![0xEF, 0xBB, 0xBF, b'x', b'\n'],
            vec![b'c', 0xE9, b'\n'],
        ];
        samples.push([0xFF, 0xFE].into_iter().chain("h\u{e9}\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect());
        for s in samples {
            let (text, enc) = decode(&s);
            let d = Doc { lines: split_lines(&text), enc, ..Default::default() };
            assert_eq!(d.to_bytes(), s);
        }
    }
}
