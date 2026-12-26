//! quick-xml errors as text.

/// `Display` names only the family of an error: its `source` says what is wrong.
pub fn reason(e: quick_xml::Error) -> String {
    match std::error::Error::source(&e) {
        Some(cause) => format!("{e}: {cause}"),
        None => e.to_string(),
    }
}
