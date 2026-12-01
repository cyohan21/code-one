use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub project: Option<String>,
    pub task: Option<String>,
    pub editor: Option<(String, usize)>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Request {
    pub ticket: u64,
    pub scope: Scope,
    #[serde(flatten)]
    pub action: Action,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Action {
    Search {
        query: String,
    },
    Read {
        folder: String,
        path: String,
        lines: Option<Lines>,
        prefer_buffer: bool,
    },
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Found {
    pub folder: String,
    pub name: String,
    pub path: String,
    pub buffer: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Result {
    Search {
        files: Vec<Found>,
        limited: bool,
    },
    Read {
        buffer: Option<String>,
        text: Option<String>,
    },
}
pub const MAX_BYTES: usize = crate::pastes::MAX_ATTACHMENT_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    pub first: usize,
    pub last: usize,
}
impl Lines {
    pub fn validate(self) -> std::result::Result<(), &'static str> {
        if self.first == 0 || self.first > self.last || self.last > 1_000_000 {
            return Err("Use a line range between 1 and 1,000,000.");
        }
        Ok(())
    }
    pub fn extract(self, text: &str) -> std::result::Result<&str, &'static str> {
        self.validate()?;
        let mut lines = text
            .split_inclusive('\n')
            .chain((text.is_empty() || text.ends_with('\n')).then_some(""));
        let start = lines
            .by_ref()
            .take(self.first - 1)
            .map(str::len)
            .sum::<usize>();
        let mut end = start;
        for _ in self.first..=self.last {
            let line = lines
                .next()
                .ok_or("The selected line range extends past the end of the file.")?;
            end += line.len();
            if end - start > MAX_BYTES {
                return Err("The selected range exceeds the 1 MiB attachment limit.");
            }
        }
        Ok(&text[start..end])
    }
    pub fn suffix(self) -> String {
        if self.first == self.last {
            format!("#L{}", self.first)
        } else {
            format!("#L{}-L{}", self.first, self.last)
        }
    }
}
// Rune file links also accept columns. Chat includes the complete selected lines.
pub fn query(token: &str) -> (&str, Option<Lines>) {
    fn point(s: &str, hash: bool) -> Option<usize> {
        let s = if hash {
            s.strip_prefix(['L', 'l']).unwrap_or(s)
        } else {
            s
        };
        let mark = if hash {
            s.find(['c', 'C'])
        } else {
            s.find(':')
        };
        let number = if let Some(i) = mark {
            let column = &s[i + 1..];
            if !column.is_empty() && !column.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            &s[..i]
        } else {
            s
        };
        number.parse().ok()
    }
    for (i, delim) in token.char_indices().filter(|(_, c)| matches!(c, '#' | ':')) {
        let tail = &token[i + 1..];
        let hash = delim == '#';
        if hash && !tail.starts_with(['l', 'L']) {
            continue;
        }
        let (a, b) = tail.split_once('-').unwrap_or((tail, tail));
        if let (Some(first), Some(last)) = (point(a, hash), point(b, hash)) {
            return (&token[..i], Some(Lines { first, last }));
        }
    }
    (token, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_links_preserve_bytes_and_check_boundaries() {
        let sample = "one\r\ntwo 東京\r\nthree\r\n";
        for input in ["lib.rs#L2-L3", "lib.rs:2-3", "lib.rs#L2C4-L3C6"] {
            let (path, lines) = query(input);
            assert_eq!(path, "lib.rs");
            assert_eq!(lines.unwrap().extract(sample), Ok("two 東京\r\nthree\r\n"));
        }
        assert_eq!(query("lib.rs:2:3").1.unwrap().suffix(), "#L2");
        assert_eq!(Lines { first: 4, last: 4 }.extract(sample), Ok(""));
        for (first, last) in [(0, 1), (2, 1), (4, 5), (1, 1_000_001)] {
            assert!(Lines { first, last }.extract(sample).is_err());
        }
        assert!(
            Lines { first: 1, last: 1 }
                .extract(&"a".repeat(MAX_BYTES + 1))
                .is_err()
        );
    }
}
