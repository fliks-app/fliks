//! Debug and parity guard (`image-store.md` "Keys"): a response, hub event or push body that carries a
//! keyless image URL, or an absolute URL on an image host, is a bug in an emitter. Never in a release build.
use super::paths::canonical;
use crate::sync::RwLockExt;
use serde_json::Value;
use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, RwLock};

/// Keyless images found in hub events and push bodies; the IT harness asserts it stays zero.
static VIOLATIONS: AtomicU64 = AtomicU64::new(0);

pub fn violations() -> u64 {
    VIOLATIONS.load(Ordering::Relaxed)
}

static HOSTS: LazyLock<RwLock<Vec<String>>> = LazyLock::new(RwLock::default);

/// Image hosts of the registered providers (the union over every server of the process).
pub fn register_hosts(hosts: &[String]) {
    let mut all = HOSTS.write_clean();
    for h in hosts {
        if !all.contains(h) {
            all.push(h.clone());
        }
    }
}

fn on_image_host(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', ':']).next().unwrap_or_default();
    HOSTS
        .read_clean()
        .iter()
        .any(|h| host == h || host.ends_with(&format!(".{h}")))
}

/// The `/api/images/...` part of a value that is a path or an absolute URL carrying one.
fn images_part(s: &str) -> Option<&str> {
    if s.starts_with("/api/images/") {
        return Some(s);
    }
    let rest = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))?;
    rest.find("/api/images/").map(|i| &rest[i..])
}

/// Whether one string value is a keyless image reference.
fn offends(s: &str) -> bool {
    if let Some(p) = images_part(s) {
        return p.starts_with("/api/images/remote?")
            || canonical(p).is_some_and(|c| c.key.is_none());
    }
    on_image_host(s)
}

fn walk(v: &Value, path: &mut String) -> Option<String> {
    match v {
        Value::String(s) => offends(s).then(|| path.clone()),
        Value::Array(a) => a.iter().enumerate().find_map(|(i, e)| {
            let n = path.len();
            let _ = write!(path, "[{i}]");
            let r = walk(e, path);
            path.truncate(n);
            r
        }),
        Value::Object(m) => m.iter().find_map(|(k, e)| {
            let n = path.len();
            path.push('.');
            path.push_str(k);
            let r = walk(e, path);
            path.truncate(n);
            r
        }),
        _ => None,
    }
}

/// The JSON field of the first offending value, never the value.
pub fn scan_json(v: &Value) -> Option<String> {
    walk(v, &mut String::new())
}

/// The element or attribute of the first offending value of an XML body.
pub fn scan_xml(body: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = body[from..].find("/api/images/") {
        let at = from + i;
        let start = body[..at].rfind(['"', '>']).map_or(0, |p| p + 1);
        let end = body[at..].find(['"', '<']).map_or(body.len(), |p| at + p);
        if offends(&body[start..end]) {
            let before = &body[..start];
            let name = if let Some(attr) = before.strip_suffix("=\"") {
                attr.rsplit(|c: char| c.is_whitespace())
                    .next()
                    .unwrap_or_default()
            } else {
                before
                    .rfind('<')
                    .map(|t| {
                        before[t + 1..]
                            .split(|c: char| c.is_whitespace() || c == '>')
                            .next()
                            .unwrap_or_default()
                    })
                    .unwrap_or_default()
            };
            return Some(name.to_owned());
        }
        from = end.max(at + 1);
    }
    None
}

/// The raw form of a keyed image URL (a key stripped, a keyed remote URL decoded): tests that pin the
/// stored value of a response compare after this.
pub fn unkey(s: &str) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    if let Some(rest) = s.strip_prefix("/api/images/remote/")
        && let Some((_, b)) = rest.split_once('/')
        && let Ok(raw) = B64.decode(b.split('?').next().unwrap_or_default())
        && let Ok(url) = String::from_utf8(raw)
    {
        return url;
    }
    let Some(p) = canonical(s).filter(|p| p.key.is_some()) else {
        return s.to_owned();
    };
    let query = s.find('?').map_or("", |i| &s[i..]);
    if matches!(p.kind, "media" | "request") {
        format!(
            "/api/images/{}/{}/{}{query}",
            p.kind,
            p.id,
            p.variant.unwrap_or("poster")
        )
    } else {
        format!("/api/images/{}/{}{query}", p.kind, p.id)
    }
}

/// `unkey` over every string of a JSON value.
pub fn unkey_json(v: &mut Value) {
    match v {
        Value::String(s) => *s = unkey(s),
        Value::Array(a) => a.iter_mut().for_each(unkey_json),
        Value::Object(m) => m.values_mut().for_each(unkey_json),
        _ => {}
    }
}

/// An event or push body that must never carry a keyless image: logs where and counts it.
pub fn deny_json(what: &str, v: &Value) {
    if let Some(field) = scan_json(v) {
        VIOLATIONS.fetch_add(1, Ordering::Relaxed);
        tracing::error!("keyless image URL in {what}: field {field}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn flags_keyless_images_only() {
        register_hosts(&["image.example".into()]);
        let bad = [
            "/api/images/media/1/poster",
            "/api/images/person/5?v=a",
            "/api/images/remote?url=x",
            "https://srv/api/images/user/2",
            "https://cdn.image.example/p.jpg",
        ];
        for b in bad {
            assert_eq!(
                scan_json(&json!({"a": [{"b": b}]})).as_deref(),
                Some(".a[0].b")
            );
        }
        let ok = [
            "/api/images/media/1/poster/AAAAAAAAAAAAAAAAAAAAAA",
            "/api/images/person/5/AAAAAAAAAAAAAAAAAAAAAA?v=a",
            "/api/images/remote/AAAAAAAAAAAAAAAAAAAAAA/aHR0cHM",
            "/api/livetv/channels/1/logo",
            "https://other.example/x.jpg",
        ];
        for o in ok {
            assert_eq!(scan_json(&json!({ "a": o })), None, "{o}");
        }
    }

    #[test]
    fn flags_xml_attribute_and_element() {
        assert_eq!(
            scan_xml(r#"<a coverArt="/api/images/media/1/poster"/>"#).as_deref(),
            Some("coverArt")
        );
        assert_eq!(
            scan_xml("<root><link>/api/images/season/1</link></root>").as_deref(),
            Some("link")
        );
        assert_eq!(
            scan_xml(r#"<a href="/api/images/media/1/poster/AAAAAAAAAAAAAAAAAAAAAA"/>"#),
            None
        );
    }
}

#[cfg(test)]
mod source_tests {
    use std::path::Path;

    fn visit(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "images" && n != "tests") {
                    visit(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                let n = p.file_name().unwrap().to_string_lossy().into_owned();
                if n != "tests.rs" && !n.ends_with("_tests.rs") {
                    out.push(p);
                }
            }
        }
    }

    /// No code outside `images/` formats an `/api/images/` path: it goes through `Target` and the ring.
    #[test]
    fn no_image_path_literal_outside_the_image_module() {
        let mut files = vec![];
        visit(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut found = vec![];
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            let code = src.split("#[cfg(test)]").next().unwrap();
            for (i, l) in code.lines().enumerate() {
                let t = l.trim_start();
                let reads = [
                    "starts_with(",
                    "strip_prefix(",
                    "contains(",
                    "split_once(",
                    "image_url(",
                ]
                .iter()
                .any(|p| l.contains(p));
                if l.contains("/api/images/") && !t.starts_with("//") && !reads {
                    found.push(format!("{}:{}", f.display(), i + 1));
                }
            }
        }
        assert!(found.is_empty(), "image path literals: {found:#?}");
    }
}
