pub mod auth;
pub mod client;
pub mod cookies;
pub mod csp;
pub mod error;
pub mod json;
pub mod kinds;
pub mod layers;
pub mod origin;
pub mod static_files;
pub mod validate;

pub use error::AppError;
pub use origin::{client_ip, public_base, request_origin};

/// The first value of `key` in a query string.
pub(crate) fn param<'a>(q: &'a [(String, String)], key: &str) -> Option<&'a str> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// A bare `@Query` string: a repeated key is joined with `,`.
pub fn bare(pairs: &[(String, String)], key: &str) -> Option<String> {
    let v: Vec<&str> = pairs
        .iter()
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .collect();
    (!v.is_empty()).then(|| v.join(","))
}
