//! Images a provider plugin serves itself (`provider-plugins.md` rule 18e): a guest writes
//! `plugin:<ref>`, the host stamps it `plugin://<plugin id>/<ref as one path segment>`.
use super::legal_plugin_id;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::Value;

const GUEST: &str = "plugin:";
const STAMPED: &str = "plugin://";
/// The longest `<ref>`, in bytes.
pub const MAX_REF: usize = 1024;
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The keys of a record, at any depth, that name an image the core downloads or serves.
pub const IMAGE_KEYS: [&str; 8] = [
    "posterUrl",
    "fanartUrl",
    "logoUrl",
    "additionalFanartUrls",
    "stillUrl",
    "avatarUrl",
    "coverUrl",
    "artwork",
];

fn legal_ref(r: &str) -> bool {
    (1..=MAX_REF).contains(&r.len()) && !r.starts_with('/') && !r.chars().any(char::is_control)
}

/// Whether `v` names a plugin's image rather than an address: either form, in any case.
pub fn is_reference(v: &str) -> bool {
    v.get(..GUEST.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(GUEST))
}

/// The stamped form of a guest's `plugin:<ref>`; `None` when it breaks the grammar.
pub fn stamp(plugin_id: &str, v: &str) -> Option<String> {
    let r = v.strip_prefix(GUEST).filter(|r| legal_ref(r))?;
    legal_plugin_id(plugin_id)
        .then(|| format!("{STAMPED}{plugin_id}/{}", utf8_percent_encode(r, SEGMENT)))
}

/// The plugin id and the exact `<ref>` of a stamped reference; `None` for any other text.
pub fn parse(v: &str) -> Option<(&str, String)> {
    let (id, seg) = v.strip_prefix(STAMPED)?.split_once('/')?;
    let r = percent_decode_str(seg).decode_utf8().ok()?;
    // Only the encoding `stamp` writes: one stored value per reference.
    let canonical = utf8_percent_encode(&r, SEGMENT).to_string() == seg;
    (legal_plugin_id(id) && legal_ref(&r) && canonical).then(|| (id, r.into_owned()))
}

/// Stamps the references under the image keys of a record at any depth; one the plugin may not
/// write (`allowed` false) or that breaks the grammar is removed. Answers how many were removed.
pub fn stamp_record(v: &mut Value, plugin_id: &str, allowed: bool) -> usize {
    let stamped = |s: &str| allowed.then(|| stamp(plugin_id, s)).flatten();
    let mut dropped = 0;
    match v {
        Value::Object(o) => o.retain(|k, x| {
            if !IMAGE_KEYS.contains(&k.as_str()) {
                dropped += stamp_record(x, plugin_id, allowed);
                return true;
            }
            let mut keep = |e: &mut Value| match e {
                Value::String(s) if is_reference(s) => match stamped(s) {
                    Some(st) => {
                        *s = st;
                        true
                    }
                    None => {
                        dropped += 1;
                        false
                    }
                },
                _ => true,
            };
            match x {
                Value::Array(a) => {
                    a.retain_mut(&mut keep);
                    true
                }
                one => keep(one),
            }
        }),
        Value::Array(a) => {
            dropped = a
                .iter_mut()
                .map(|x| stamp_record(x, plugin_id, allowed))
                .sum()
        }
        _ => {}
    }
    dropped
}
