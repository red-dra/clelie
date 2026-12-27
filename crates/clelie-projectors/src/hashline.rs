use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HashlineError {
    #[error("line {line} is out of bounds (file has {total_lines} lines)")]
    OutOfBounds { line: usize, total_lines: usize },
    #[error("invalid range: start_line ({start}) > end_line ({end})")]
    InvalidRange { start: usize, end: usize },
    #[error("stale hash on line {line}: expected '{expected}', actual '{actual}' — re-read file before editing")]
    HashMismatch {
        line: usize,
        expected: String,
        actual: String,
    },
    #[error("invalid anchor '{raw}': expected format '<line>:<2-hex-hash>' (e.g. '12:a3')")]
    InvalidAnchor { raw: String },
}

/// Computes a short deterministic 2-hex-char content hash for a single line.
/// Trims trailing `\r` so CRLF/LF differences don't break anchors.
pub fn line_hash(line: &str) -> String {
    let normalized = line.trim_end_matches('\r');
    let digest = Sha256::digest(normalized.as_bytes());
    format!("{:02x}", digest[0])
}

/// Annotates file contents with immutable line:hash prefixes (`1:a3| fn main() {`).
pub fn annotate(content: &str) -> String {
    if content.is_empty() {
        return String::new();
    }
    content
        .lines()
        .enumerate()
        .map(|(idx, line)| {
            let line_no = idx + 1;
            let hash = line_hash(line);
            format!("{line_no}:{hash}| {line}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashAnchor {
    pub line: usize,
    pub hash: String,
}

impl HashAnchor {
    pub fn parse(raw: &str) -> Result<Self, HashlineError> {
        let trimmed = raw.trim();
        let (line_str, hash_str) = trimmed.split_once(':').ok_or_else(|| {
            HashlineError::InvalidAnchor {
                raw: raw.to_string(),
            }
        })?;
        let line: usize = line_str
            .parse()
            .map_err(|_| HashlineError::InvalidAnchor {
                raw: raw.to_string(),
            })?;
        let hash = hash_str.trim().to_ascii_lowercase();
        if hash.len() != 2 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(HashlineError::InvalidAnchor {
                raw: raw.to_string(),
            });
        }
        if line == 0 && hash != "00" {
            return Err(HashlineError::InvalidAnchor {
                raw: raw.to_string(),
            });
        }
        Ok(Self { line, hash })
    }
}

/// Compiled-proof witness: a `VerifiedHashSpan` can ONLY exist when:
/// 1. Both anchors parsed cleanly,
/// 2. `1 <= start_line <= end_line <= total_lines`, AND
/// 3. Both boundary line hashes match the live file content.
///
/// Private fields make an unverified or stale edit **unrepresentable** at the type level.
#[derive(Debug)]
pub struct VerifiedHashSpan<'a> {
    lines: Vec<&'a str>,
    line_ending: &'static str,
    trailing_newline: bool,
    start_idx: usize,
    end_exclusive: usize,
}

impl<'a> VerifiedHashSpan<'a> {
    pub fn prove(
        content: &'a str,
        start_anchor: &str,
        end_anchor: &str,
    ) -> Result<Self, HashlineError> {
        let start = HashAnchor::parse(start_anchor)?;
        let end = HashAnchor::parse(end_anchor)?;
        if start.line > end.line {
            return Err(HashlineError::InvalidRange {
                start: start.line,
                end: end.line,
            });
        }

        // Special verified empty-file insertion anchor `0:00`..=`0:00`.
        if start.line == 0 || end.line == 0 {
            if start.line != 0 || end.line != 0 {
                return Err(HashlineError::InvalidRange {
                    start: start.line,
                    end: end.line,
                });
            }
            if !content.is_empty() {
                return Err(HashlineError::HashMismatch {
                    line: 0,
                    expected: "00 (empty file)".to_string(),
                    actual: "non-empty file".to_string(),
                });
            }
            return Ok(Self {
                lines: Vec::new(),
                line_ending: "\n",
                trailing_newline: true,
                start_idx: 0,
                end_exclusive: 0,
            });
        }

        let line_ending = if content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let lines: Vec<&'a str> = content.lines().collect();
        let total = lines.len();

        if start.line > total {
            return Err(HashlineError::OutOfBounds {
                line: start.line,
                total_lines: total,
            });
        }
        if end.line > total {
            return Err(HashlineError::OutOfBounds {
                line: end.line,
                total_lines: total,
            });
        }

        let actual_start = line_hash(lines[start.line - 1]);
        if actual_start != start.hash {
            return Err(HashlineError::HashMismatch {
                line: start.line,
                expected: start.hash,
                actual: actual_start,
            });
        }

        let actual_end = line_hash(lines[end.line - 1]);
        if actual_end != end.hash {
            return Err(HashlineError::HashMismatch {
                line: end.line,
                expected: end.hash,
                actual: actual_end,
            });
        }

        Ok(Self {
            lines,
            line_ending,
            trailing_newline: content.ends_with('\n'),
            start_idx: start.line - 1,
            end_exclusive: end.line,
        })
    }

    /// Infallible edit application—safe by construction because `self` is a verified witness.
    pub fn apply(self, replacement: &str) -> String {
        let mut owned: Vec<String> = self
            .lines
            .into_iter()
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        let new_lines: Vec<String> = if replacement.is_empty() {
            Vec::new()
        } else {
            replacement
                .lines()
                .map(|l| l.trim_end_matches('\r').to_string())
                .collect()
        };
        owned.splice(self.start_idx..self.end_exclusive, new_lines);
        let mut out = owned.join(self.line_ending);
        if self.trailing_newline && !owned.is_empty() {
            out.push_str(self.line_ending);
        }
        out
    }
}

/// Convenience wrapper: proves the span first, then applies the infallible replacement.
pub fn apply_hashline_replace(
    content: &str,
    start_anchor: &str,
    end_anchor: &str,
    replacement: &str,
) -> Result<String, HashlineError> {
    let span = VerifiedHashSpan::prove(content, start_anchor, end_anchor)?;
    Ok(span.apply(replacement))
}
