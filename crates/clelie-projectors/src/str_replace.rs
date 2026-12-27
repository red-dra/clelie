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

/// Performs an exact, unique `str_replace` edit (with CRLF `\r\n` normalization fallback when
/// `read_file` supplied LF-normalized lines from a CRLF file).
pub fn apply_str_replace(
    content: &str,
    old_text: &str,
    new_text: &str,
) -> Result<String, StrReplaceError> {
    if old_text.is_empty() {
        if content.is_empty() {
            return Ok(new_text.to_string());
        }
        return Err(StrReplaceError::EmptyTarget);
    }
    let count = content.matches(old_text).count();
    match count {
        0 => {
            if content.contains("\r\n") && !old_text.contains('\r') && old_text.contains('\n') {
                let crlf_old = old_text.replace('\n', "\r\n");
                let crlf_count = content.matches(&crlf_old).count();
                return match crlf_count {
                    0 => Err(StrReplaceError::NotFound),
                    1 => {
                        let crlf_new = if new_text.contains('\r') {
                            new_text.to_string()
                        } else {
                            new_text.replace('\n', "\r\n")
                        };
                        Ok(content.replacen(&crlf_old, &crlf_new, 1))
                    }
                    n => Err(StrReplaceError::AmbiguousMatch { count: n }),
                };
            }
            Err(StrReplaceError::NotFound)
        }
        1 => {
            let adapted_new = if content.contains("\r\n")
                && !content.contains("\n\n")
                && !new_text.contains('\r')
                && new_text.contains('\n')
            {
                std::borrow::Cow::Owned(new_text.replace('\n', "\r\n"))
            } else {
                std::borrow::Cow::Borrowed(new_text)
            };
            Ok(content.replacen(old_text, adapted_new.as_ref(), 1))
        }
        n => Err(StrReplaceError::AmbiguousMatch { count: n }),
    }
}
