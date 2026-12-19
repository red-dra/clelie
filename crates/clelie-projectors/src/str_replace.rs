use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StrReplaceError {
    #[error("old_text was empty; provide a non-empty target block")]
    EmptyTarget,
    #[error("old_text not found in file (possible whitespace or indentation mismatch)")]
    NotFound,
    #[error("old_text matched {count} times; provide more surrounding context to make it unique")]
    AmbiguousMatch { count: usize },
}

/// Performs an exact, unique `str_replace` edit.
pub fn apply_str_replace(
    content: &str,
    old_text: &str,
    new_text: &str,
) -> Result<String, StrReplaceError> {
    if old_text.is_empty() {
        return Err(StrReplaceError::EmptyTarget);
    }
    let count = content.matches(old_text).count();
    match count {
        0 => Err(StrReplaceError::NotFound),
        1 => Ok(content.replacen(old_text, new_text, 1)),
        n => Err(StrReplaceError::AmbiguousMatch { count: n }),
    }
}
