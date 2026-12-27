use thiserror::Error;

const MAX_HUNK_OFFSET_LINES: usize = 3;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PatchError {
    #[error("patch contained no valid '@@' hunks or changes")]
    EmptyPatch,
    #[error("multi-file or file-deletion patches are not allowed in single-file apply_patch; submit one file edit per call")]
    MultiFileUnsupported,
    #[error("invalid unified diff hunk header `{header}`")]
    InvalidHunkHeader { header: String },
    #[error("patch hunk context/deletion mismatch near `{line}`")]
    ContextMismatch { line: String },
    #[error("ambiguous patch hunk matched {count} locations near `{line}` — include more context lines or accurate `@@ -line,count @@` coordinates")]
    AmbiguousHunk { count: usize, line: String },
}

#[derive(Debug, Clone)]
enum HunkOp {
    Context(String),
    Remove(String),
    Add(String),
}

#[derive(Debug, Clone)]
struct ParsedHunk {
    /// Optional `(old_start, old_count)` parsed from `@@ -old_start[,old_count] +new_start[,new_count] @@`.
    old_coords: Option<(usize, usize)>,
    new_count: Option<usize>,
    seen_old: usize,
    seen_new: usize,
    pending_empty_context: usize,
    ops: Vec<HunkOp>,
}

impl ParsedHunk {
    fn is_declared_complete(&self) -> bool {
        match (self.old_coords, self.new_count) {
            (Some((_, old_n)), Some(new_n)) => {
                !self.ops.is_empty() && self.seen_old >= old_n && self.seen_new >= new_n
            }
            _ => false,
        }
    }

    fn flush_pending_empty(&mut self) {
        for _ in 0..self.pending_empty_context {
            self.seen_old += 1;
            self.seen_new += 1;
            self.ops.push(HunkOp::Context(String::new()));
        }
        self.pending_empty_context = 0;
    }
}

fn parse_range_spec(token: &str, prefix: char, full_line: &str) -> Result<(usize, usize), PatchError> {
    let nums = token
        .strip_prefix(prefix)
        .ok_or_else(|| PatchError::InvalidHunkHeader {
            header: full_line.to_string(),
        })?;
    match nums.split_once(',') {
        Some((s, c)) => {
            let start = s
                .parse::<usize>()
                .map_err(|_| PatchError::InvalidHunkHeader {
                    header: full_line.to_string(),
                })?;
            let count = c
                .parse::<usize>()
                .map_err(|_| PatchError::InvalidHunkHeader {
                    header: full_line.to_string(),
                })?;
            Ok((start, count))
        }
        None => {
            let start = nums
                .parse::<usize>()
                .map_err(|_| PatchError::InvalidHunkHeader {
                    header: full_line.to_string(),
                })?;
            Ok((start, 1))
        }
    }
}

/// Parses `@@ -old_start[,old_count] +new_start[,new_count] @@` coordinates when present.
/// Bare `@@` or Codex-style `@@ fn foo()` headers return `(None, None)`.
fn parse_hunk_coords(line: &str) -> Result<(Option<(usize, usize)>, Option<usize>), PatchError> {
    let rest = line.strip_prefix("@@").unwrap_or("").trim();
    if rest.is_empty() {
        return Ok((None, None));
    }
    let header_body = match rest.find("@@") {
        Some(idx) => rest[..idx].trim(),
        None => return Ok((None, None)),
    };
    if !header_body.starts_with('-') {
        return Ok((None, None));
    }
    let mut parts = header_body.split_whitespace();
    let old_token = parts.next().unwrap_or("");
    let old_coords = parse_range_spec(old_token, '-', line)?;
    let new_count = match parts.next() {
        Some(tok) if tok.starts_with('+') => Some(parse_range_spec(tok, '+', line)?.1),
        _ => None,
    };
    Ok((Some(old_coords), new_count))
}

/// Applies a single-file unified diff / Codex-style patch (`@@ ... @@` hunks with ` `, `-`, `+` lines)
/// to `content`. Honors `@@ -line,count @@` hunk coordinates, rejects ambiguous multi-match hunks,
/// handles Codex `*** End of File` markers, rejects multi-file `diff -u` / Codex patches,
/// and preserves deleted `-- ...` (`--- ...`) and added `++ ...` (`+++ ...`) lines inside active hunks.
pub fn apply_unified_patch(content: &str, patch: &str) -> Result<String, PatchError> {
    let mut hunks: Vec<ParsedHunk> = Vec::new();
    let mut current: Option<ParsedHunk> = None;
    let mut saw_any_file_header = false;

    for raw_line in patch.lines() {
        let line = raw_line.trim_end_matches('\r');

        if line.starts_with("*** End Patch") {
            if let Some(h) = current.take() {
                if !h.ops.is_empty() {
                    hunks.push(h);
                }
            }
            continue;
        }

        if line.starts_with("*** Begin Patch")
            || line.starts_with("*** End of File")
            || line.starts_with("\\ No newline")
        {
            continue;
        }

        if line.starts_with("*** Delete File:")
            || line.starts_with("*** Move to:")
            || (current.is_none() && line.starts_with("deleted file mode "))
        {
            return Err(PatchError::MultiFileUnsupported);
        }

        if line.starts_with("diff --git ")
            || line.starts_with("*** Update File:")
            || line.starts_with("*** Add File:")
        {
            if current.is_some() || !hunks.is_empty() || saw_any_file_header {
                return Err(PatchError::MultiFileUnsupported);
            }
            saw_any_file_header = true;
            continue;
        }

        if line.starts_with("--- ") || line.starts_with("+++ ") {
            if current.is_none() && hunks.is_empty() {
                if line == "+++ /dev/null" || line.starts_with("+++ /dev/null\t") {
                    return Err(PatchError::MultiFileUnsupported);
                }
                continue;
            }
            if current.as_ref().is_none_or(ParsedHunk::is_declared_complete) {
                return Err(PatchError::MultiFileUnsupported);
            }
        }

        if current.is_none()
            && hunks.is_empty()
            && (line.starts_with("index ")
                || line.starts_with("new file mode ")
                || line.starts_with("old mode ")
                || line.starts_with("new mode "))
        {
            continue;
        }

        if line.starts_with("@@") {
            let (old_coords, new_count) = parse_hunk_coords(line)?;
            if let Some(h) = current.take() {
                if !h.ops.is_empty() {
                    hunks.push(h);
                }
            }
            current = Some(ParsedHunk {
                old_coords,
                new_count,
                seen_old: 0,
                seen_new: 0,
                pending_empty_context: 0,
                ops: Vec::new(),
            });
            continue;
        }

        if let Some(ref mut h) = current {
            if let Some(rest) = line.strip_prefix('+') {
                h.flush_pending_empty();
                h.seen_new += 1;
                h.ops.push(HunkOp::Add(rest.to_string()));
            } else if let Some(rest) = line.strip_prefix('-') {
                h.flush_pending_empty();
                h.seen_old += 1;
                h.ops.push(HunkOp::Remove(rest.to_string()));
            } else if let Some(rest) = line.strip_prefix(' ') {
                h.flush_pending_empty();
                h.seen_old += 1;
                h.seen_new += 1;
                h.ops.push(HunkOp::Context(rest.to_string()));
            } else if line.is_empty() {
                // Buffer unprefixed empty lines; only materialize as `Context("")` if another
                // hunk op (`+`, `-`, ` `) follows in the same hunk (discarding trailing/inter-hunk blanks).
                h.pending_empty_context += 1;
            } else {
                return Err(PatchError::ContextMismatch {
                    line: line.to_string(),
                });
            }
        } else if line.is_empty() {
            continue;
        } else if let Some(rest) = line.strip_prefix('+') {
            if !content.is_empty() || !hunks.is_empty() {
                return Err(PatchError::InvalidHunkHeader {
                    header: line.to_string(),
                });
            }
            let h = current.get_or_insert_with(|| ParsedHunk {
                old_coords: None,
                new_count: None,
                seen_old: 0,
                seen_new: 0,
                pending_empty_context: 0,
                ops: Vec::new(),
            });
            h.seen_new += 1;
            h.ops.push(HunkOp::Add(rest.to_string()));
        } else {
            return Err(PatchError::InvalidHunkHeader {
                header: line.to_string(),
            });
        }
    }

    if let Some(h) = current {
        if !h.ops.is_empty() {
            hunks.push(h);
        }
    }

    if hunks.is_empty() {
        return Err(PatchError::EmptyPatch);
    }

    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = if content.is_empty() {
        true
    } else {
        content.ends_with('\n')
    };
    let mut lines: Vec<String> = content
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    let original_len = lines.len();
    let mut search_from: usize = 0;
    let mut line_delta: isize = 0;

    for hunk in hunks {
        let expected_old: Vec<&str> = hunk
            .ops
            .iter()
            .filter_map(|op| match op {
                HunkOp::Context(s) | HunkOp::Remove(s) => Some(s.as_str()),
                HunkOp::Add(_) => None,
            })
            .collect();

        let replacement: Vec<String> = hunk
            .ops
            .iter()
            .filter_map(|op| match op {
                HunkOp::Context(s) | HunkOp::Add(s) => Some(s.clone()),
                HunkOp::Remove(_) => None,
            })
            .collect();

        if expected_old.is_empty() {
            let insert_at = match hunk.old_coords {
                Some((old_start, old_count)) => {
                    if old_count != 0 {
                        return Err(PatchError::ContextMismatch {
                            line: format!(
                                "@@ -{old_start},{old_count} @@ declared {old_count} old line(s) but hunk provided 0"
                            ),
                        });
                    }
                    if old_start > original_len && !(original_len == 0 && old_start == 1) {
                        return Err(PatchError::ContextMismatch {
                            line: format!(
                                "@@ -{old_start},0 @@ out of bounds (file has {original_len} lines)"
                            ),
                        });
                    }
                    let target_isize = if original_len == 0 {
                        0
                    } else {
                        (old_start as isize) + line_delta
                    };
                    if target_isize < (search_from as isize) || (target_isize as usize) > lines.len()
                    {
                        return Err(PatchError::ContextMismatch {
                            line: format!("@@ -{old_start},0 @@ overlaps prior hunk or out of bounds"),
                        });
                    }
                    target_isize as usize
                }
                None => {
                    if lines.is_empty() && search_from == 0 {
                        0
                    } else {
                        let preview = replacement.first().cloned().unwrap_or_default();
                        return Err(PatchError::AmbiguousHunk {
                            count: lines.len() + 1,
                            line: preview,
                        });
                    }
                }
            };

            let added_len = replacement.len();
            lines.splice(insert_at..insert_at, replacement);
            line_delta += added_len as isize;
            search_from = insert_at + added_len;
            continue;
        }

        if expected_old.len() + search_from > lines.len() {
            return Err(PatchError::ContextMismatch {
                line: expected_old[0].to_string(),
            });
        }

        let mut matches: Vec<usize> = Vec::new();
        for pos in search_from..=(lines.len() - expected_old.len()) {
            let ok = expected_old
                .iter()
                .enumerate()
                .all(|(offset, &exp)| lines[pos + offset] == exp);
            if ok {
                matches.push(pos);
            }
        }

        if matches.is_empty() {
            return Err(PatchError::ContextMismatch {
                line: expected_old[0].to_string(),
            });
        }

        let pos = if matches.len() == 1 {
            matches[0]
        } else if let Some((old_start, _old_count)) = hunk.old_coords {
            let expected_isize = (old_start.saturating_sub(1) as isize) + line_delta;
            let min_dist = matches
                .iter()
                .map(|&p| ((p as isize) - expected_isize).unsigned_abs())
                .min()
                .unwrap_or(usize::MAX);
            let best: Vec<usize> = matches
                .iter()
                .copied()
                .filter(|&p| ((p as isize) - expected_isize).unsigned_abs() == min_dist)
                .collect();
            if min_dist <= MAX_HUNK_OFFSET_LINES && best.len() == 1 {
                best[0]
            } else {
                return Err(PatchError::AmbiguousHunk {
                    count: matches.len(),
                    line: expected_old[0].to_string(),
                });
            }
        } else {
            return Err(PatchError::AmbiguousHunk {
                count: matches.len(),
                line: expected_old[0].to_string(),
            });
        };

        let old_len = expected_old.len();
        let new_len = replacement.len();
        lines.splice(pos..(pos + old_len), replacement);
        line_delta += (new_len as isize) - (old_len as isize);
        search_from = pos + new_len;
    }

    let mut out = lines.join(line_ending);
    if trailing_newline && !lines.is_empty() {
        out.push_str(line_ending);
    }
    Ok(out)
}
