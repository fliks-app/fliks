//! Keys in image URLs (`docs/spec/image-store.md` "Keys"): an HMAC of the image identity under a secret
//! held in `image_keys`. The SQL face is `image_url()`; both replay `fixtures/image-keys/vectors.json`.
use super::paths::{Target, canonical};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tokio::sync::RwLock;

const BLOCK: usize = 64;
/// Settings key of the grace for keyless URLs (`images.md`).
const KEYLESS_UNTIL: &str = "images.keyless_until";

/// A 32-byte secret as the two HMAC pads, the only form it is stored in.
#[derive(Clone)]
pub struct Pads {
    ipad: [u8; BLOCK],
    opad: [u8; BLOCK],
}

impl Pads {
    pub fn from_secret(secret: &[u8; 32]) -> Self {
        let (mut ipad, mut opad) = ([0x36; BLOCK], [0x5c; BLOCK]);
        for (i, b) in secret.iter().enumerate() {
            ipad[i] ^= b;
            opad[i] ^= b;
        }
        Self { ipad, opad }
    }

    fn random() -> Self {
        let mut s = [0u8; 32];
        getrandom::fill(&mut s).expect("os rng");
        Self::from_secret(&s)
    }

    fn from_rows(ipad: &[u8], opad: &[u8]) -> Option<Self> {
        Some(Self {
            ipad: ipad.try_into().ok()?,
            opad: opad.try_into().ok()?,
        })
    }

    /// The first 16 bytes of `sha256(opad || sha256(ipad || identity))`.
    fn mac(&self, identity: &str) -> [u8; 16] {
        let inner = Sha256::new()
            .chain_update(self.ipad)
            .chain_update(identity)
            .finalize();
        let outer = Sha256::new()
            .chain_update(self.opad)
            .chain_update(inner)
            .finalize();
        outer[..16].try_into().expect("16 of 32 bytes")
    }

    fn key(&self, identity: &str) -> String {
        B64.encode(self.mac(identity))
    }

    fn verify(&self, identity: &str, key: &str) -> bool {
        // A string that does not decode to exactly 16 bytes has no valid key.
        let Ok(given) = B64.decode(key) else {
            return false;
        };
        given.ct_eq(&self.mac(identity)).into()
    }
}

/// The keys of one moment: what `Keys::ring` hands a request.
pub struct Ring {
    image: Pads,
    previous: Option<(Pads, DateTime<Utc>)>,
    abs: Pads,
    keyless_until: Option<DateTime<Utc>>,
}

impl Ring {
    /// The keyed form of a stored value, like `image_url()`: a canonical `/api/images/...` path gains its
    /// key, an http(s) URL becomes the keyed remote form, a keyed value and anything else stay as they are.
    pub fn wrap(&self, raw: &str) -> String {
        if raw.starts_with("http://") || raw.starts_with("https://") {
            return format!(
                "/api/images/remote/{}/{}",
                self.image.key(&format!("remote/{raw}")),
                B64.encode(raw)
            );
        }
        let Some(p) = canonical(raw) else {
            return raw.to_owned();
        };
        if p.key.is_some() {
            return raw.to_owned();
        }
        let key = self.image.key(&format!("{}/{}", p.kind, p.id));
        let query = raw.find('?').map_or("", |i| &raw[i..]);
        if matches!(p.kind, "media" | "request") {
            let v = p.variant.unwrap_or("poster");
            format!("/api/images/{}/{}/{v}/{key}{query}", p.kind, p.id)
        } else {
            format!("/api/images/{}/{}/{key}{query}", p.kind, p.id)
        }
    }

    pub fn wrap_opt(&self, raw: Option<&str>) -> Option<String> {
        raw.map(|r| self.wrap(r))
    }

    pub fn url(&self, t: &Target) -> String {
        self.wrap(&t.api_path())
    }

    /// `identity` is `<kind>/<id>` or `remote/<url>`; the previous key counts until it retires.
    pub fn verify(&self, identity: &str, key: &str) -> bool {
        self.image.verify(identity, key)
            || self
                .previous
                .as_ref()
                .is_some_and(|(p, until)| *until > Utc::now() && p.verify(identity, key))
    }

    pub fn keyless_allowed(&self) -> bool {
        self.keyless_until.is_some_and(|t| Utc::now() < t)
    }

    /// The opaque id of an audiobook item: `<edition>-<key>`, signed with the `abs` purpose.
    pub fn abs_id(&self, edition: i32) -> String {
        format!("{edition}-{}", self.abs.key(&format!("abs/{edition}")))
    }

    pub fn abs_edition(&self, id: &str) -> Option<i32> {
        let (n, key) = id.split_once('-')?;
        let edition = n.parse::<i32>().ok().filter(|e| e.to_string() == n)?;
        self.abs
            .verify(&format!("abs/{edition}"), key)
            .then_some(edition)
    }
}

/// Image fields of a provider result (and of any JSON value read from a stored column): their values are keyed.
const IMAGE_FIELDS: &[&str] = &[
    "posterUrl",
    "fanartUrl",
    "logoUrl",
    "stillUrl",
    "avatarUrl",
    "coverUrl",
    "coverImageUrl",
    "thumbnailUrl",
    "backdropUrl",
    "imageUrl",
    "additionalFanartUrls",
];

/// Keys every image field of a provider result in place, at any depth; a value that is not a string (or an
/// array of strings) is left alone.
pub fn wrap_fields(ring: &Ring, v: &mut serde_json::Value) {
    use serde_json::Value;
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if IMAGE_FIELDS.contains(&k.as_str()) {
                    match x {
                        Value::String(s) => *s = ring.wrap(s),
                        Value::Array(a) => {
                            for e in a {
                                if let Value::String(s) = e {
                                    *s = ring.wrap(s);
                                }
                            }
                        }
                        _ => wrap_fields(ring, x),
                    }
                } else {
                    wrap_fields(ring, x);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|e| wrap_fields(ring, e)),
        _ => {}
    }
}

/// Loads the keys on first use and again on `reload`.
pub struct Keys {
    db: PgPool,
    ring: RwLock<Option<Arc<Ring>>>,
}

impl Keys {
    pub fn new(db: PgPool) -> Self {
        Self {
            db,
            ring: RwLock::default(),
        }
    }

    /// Boot repair: a purpose without a row gets a generation 1 (a re-baselined dev database).
    pub async fn seed(db: &PgPool) -> Result<(), sqlx::Error> {
        for purpose in ["image", "abs"] {
            let p = Pads::random();
            sqlx::query(
                r#"INSERT INTO image_keys (purpose, generation, ipad, opad)
                   SELECT $1, 1, $2, $3 WHERE NOT EXISTS (SELECT 1 FROM image_keys WHERE purpose = $1)
                   ON CONFLICT DO NOTHING"#,
            )
            .bind(purpose)
            .bind(&p.ipad[..])
            .bind(&p.opad[..])
            .execute(db)
            .await?;
        }
        Ok(())
    }

    async fn load(&self) -> Result<Ring, sqlx::Error> {
        let rows = sqlx::query(
            r#"SELECT purpose, ipad, opad, "retiresAt" FROM image_keys ORDER BY purpose, generation DESC"#,
        )
        .fetch_all(&self.db)
        .await?;
        let (mut image, mut previous, mut abs) = (None, None, None);
        for r in &rows {
            let pads = Pads::from_rows(
                &r.try_get::<Vec<u8>, _>("ipad")?,
                &r.try_get::<Vec<u8>, _>("opad")?,
            )
            .ok_or_else(|| sqlx::Error::Decode("image key pads are not 64 bytes".into()))?;
            let retires: Option<DateTime<Utc>> = r.try_get("retiresAt")?;
            match r.try_get::<String, _>("purpose")?.as_str() {
                "image" if image.is_none() => image = Some(pads),
                "image" if previous.is_none() => previous = retires.map(|t| (pads, t)),
                "abs" if abs.is_none() => abs = Some(pads),
                _ => {}
            }
        }
        let until = crate::settings::text(&self.db, KEYLESS_UNTIL).await?;
        Ok(Ring {
            image: image.ok_or(sqlx::Error::RowNotFound)?,
            previous,
            abs: abs.ok_or(sqlx::Error::RowNotFound)?,
            keyless_until: until
                .and_then(|v| DateTime::parse_from_rfc3339(&v).ok())
                .map(|t| t.to_utc()),
        })
    }

    /// Re-reads `image_keys` and the grace (after a rotation or a restore).
    pub async fn reload(&self) -> Result<(), sqlx::Error> {
        let ring = Arc::new(self.load().await?);
        *self.ring.write().await = Some(ring);
        Ok(())
    }

    /// The keys, loaded on first use. A table that cannot be read is a server fault: panicking answers 500.
    pub async fn ring(&self) -> Arc<Ring> {
        if let Some(r) = self.ring.read().await.as_ref() {
            return r.clone();
        }
        let mut slot = self.ring.write().await;
        if let Some(r) = slot.as_ref() {
            return r.clone();
        }
        let ring = Arc::new(self.load().await.expect("image keys are readable"));
        *slot = Some(ring.clone());
        ring
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hmac::{Hmac, KeyInit, Mac};
    use serde_json::Value;

    const VECTORS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/image-keys/vectors.json"
    );

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn pads(v: &Value, purpose: &str) -> Pads {
        let p = &v[purpose];
        Pads::from_rows(
            &hex(p["ipad"].as_str().unwrap()),
            &hex(p["opad"].as_str().unwrap()),
        )
        .unwrap()
    }

    fn ring(v: &Value) -> Ring {
        Ring {
            image: pads(v, "image"),
            previous: None,
            abs: pads(v, "abs"),
            keyless_until: None,
        }
    }

    #[test]
    fn the_pads_compute_a_standard_hmac() {
        let secret: [u8; 32] = std::array::from_fn(|i| i as u8);
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&secret).unwrap();
        m.update(b"media/1234");
        let want = m.finalize().into_bytes();
        assert_eq!(Pads::from_secret(&secret).mac("media/1234")[..], want[..16]);
    }

    #[test]
    fn the_vectors_replay() {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(VECTORS).unwrap()).unwrap();
        let r = ring(&v);
        for c in v["cases"].as_array().unwrap() {
            assert_eq!(
                r.wrap_opt(c["input"].as_str()).as_deref(),
                c["expected"].as_str(),
                "{}",
                c["name"]
            );
        }
        for c in v["abs_ids"].as_array().unwrap() {
            let (e, id) = (
                c["edition"].as_i64().unwrap() as i32,
                c["id"].as_str().unwrap(),
            );
            assert_eq!(r.abs_id(e), id);
            assert_eq!(r.abs_edition(id), Some(e));
        }
    }

    #[test]
    fn keys_verify_only_their_entity() {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(VECTORS).unwrap()).unwrap();
        let r = ring(&v);
        let key = r.image.key("media/1");
        assert!(r.verify("media/1", &key));
        assert!(!r.verify("media/2", &key));
        assert!(!r.verify("media/1", &format!("{key}A")));
        assert!(!r.verify("media/1", &key[..21]));
        assert!(!r.verify("media/1", ""));
    }

    #[test]
    fn a_previous_key_counts_until_it_retires() {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(VECTORS).unwrap()).unwrap();
        let mut r = ring(&v);
        let old = Pads::random();
        let key = old.key("media/1");
        r.previous = Some((old.clone(), Utc::now() + chrono::Duration::days(1)));
        assert!(r.verify("media/1", &key));
        r.previous = Some((old, Utc::now() - chrono::Duration::seconds(1)));
        assert!(!r.verify("media/1", &key));
    }

    #[test]
    fn abs_ids_refuse_a_bare_or_wrong_id() {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(VECTORS).unwrap()).unwrap();
        let r = ring(&v);
        let id = r.abs_id(812);
        assert_eq!(r.abs_edition(&id), Some(812));
        for bad in [
            "812",
            "-",
            "812-",
            "0812-x",
            &id.replace("812", "813"),
            "x-abc",
        ] {
            assert_eq!(r.abs_edition(bad), None, "{bad}");
        }
        // The image key of the same entity does not sign an abs id.
        let image_key = r.image.key("abs/812");
        assert_eq!(r.abs_edition(&format!("812-{image_key}")), None);
    }
}
