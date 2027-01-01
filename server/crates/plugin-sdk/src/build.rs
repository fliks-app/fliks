//! Build and packaging (SDK-12): the release component, `plugin.json` from the template, the
//! deterministic archive, and `verify` through the host's own `inspect`.

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use fliks_plugin_manifest::archive::{pack, sha256_hex};
use fliks_plugin_manifest::manifest::{Inspected, check_files, inspect};
use fliks_plugin_manifest::trust;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TARGET: &str = "wasm32-wasip2";
/// The host's cap per entry (`plugins.md` rule 14).
pub const MAX_WASM: usize = 32 << 20;

pub type Error = String;

/// A plugin crate as `cargo metadata` describes it.
#[derive(Debug, Clone)]
pub struct Crate {
    pub dir: PathBuf,
    pub name: String,
    pub version: String,
    pub lib: String,
    pub target_dir: PathBuf,
}

fn cargo() -> Command {
    Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

impl Crate {
    pub fn at(dir: &Path) -> Result<Crate, Error> {
        let manifest = dir.join("Cargo.toml");
        let out = cargo()
            .args([
                "metadata",
                "--format-version",
                "1",
                "--no-deps",
                "--manifest-path",
            ])
            .arg(&manifest)
            .output()
            .map_err(|e| format!("cargo metadata: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        let m: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
        let manifest = manifest.canonicalize().map_err(|e| e.to_string())?;
        let pkg = m["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["manifest_path"].as_str().map(PathBuf::from).as_ref() == Some(&manifest))
            .ok_or("no package at this path")?;
        let lib = pkg["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| {
                t["kind"]
                    .as_array()
                    .is_some_and(|k| k.iter().any(|k| k == "cdylib"))
            })
            .and_then(|t| t["name"].as_str())
            .ok_or("the crate has no cdylib target")?;
        Ok(Crate {
            dir: manifest
                .parent()
                .expect("a manifest has a dir")
                .to_path_buf(),
            name: pkg["name"].as_str().unwrap_or_default().to_owned(),
            version: pkg["version"].as_str().unwrap_or_default().to_owned(),
            lib: lib.replace('-', "_"),
            target_dir: PathBuf::from(m["target_directory"].as_str().unwrap_or_default()),
        })
    }

    pub fn wasm_path(&self) -> PathBuf {
        self.target_dir
            .join(TARGET)
            .join("release")
            .join(format!("{}.wasm", self.lib))
    }

    /// `cargo build --release --target wasm32-wasip2` of this package.
    pub fn build(&self) -> Result<PathBuf, Error> {
        let status = cargo()
            .args(["build", "--release", "--target", TARGET, "--manifest-path"])
            .arg(self.dir.join("Cargo.toml"))
            .status()
            .map_err(|e| format!("cargo build: {e}"))?;
        if !status.success() {
            return Err(format!("cargo build failed: {status}"));
        }
        Ok(self.wasm_path())
    }

    pub fn template(&self) -> Result<Value, Error> {
        let p = self.dir.join("plugin.template.json");
        let t = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        serde_json::from_slice(&t).map_err(|e| format!("{}: {e}", p.display()))
    }

    /// The archive of the built component: `<id>-<version>.fkplugin` and its bytes.
    pub fn package(&self, key: Option<&SigningKey>) -> Result<(String, Vec<u8>), Error> {
        let template = self.template()?;
        let wasm = std::fs::read(self.wasm_path())
            .map_err(|e| format!("{}: {e}", self.wasm_path().display()))?;
        let logo = match template["logo"].as_str() {
            Some(name) => {
                let name = logo_name(name)?;
                let bytes =
                    std::fs::read(self.dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
                Some((name.to_owned(), bytes))
            }
            None => None,
        };
        let logo = logo.as_ref().map(|(n, b)| (n.as_str(), b.as_slice()));
        let manifest = manifest(&template, &self.version, &wasm, logo);
        let name = format!(
            "{}-{}.fkplugin",
            manifest["id"].as_str().unwrap_or_default(),
            self.version
        );
        Ok((name, archive(&manifest, &wasm, logo, key)?))
    }
}

/// The only logo names the host accepts (rule 13), checked before anything is read.
pub fn logo_name(name: &str) -> Result<&str, Error> {
    match name {
        "logo.svg" | "logo.png" => Ok(name),
        _ => Err(format!("logo {name:?} must be logo.svg or logo.png")),
    }
}

/// The template plus `version` and `files` (sha256 of `plugin.wasm` and the logo).
pub fn manifest(
    template: &Value,
    version: &str,
    wasm: &[u8],
    logo: Option<(&str, &[u8])>,
) -> Value {
    let mut m = template.clone();
    m["version"] = json!(version);
    m["files"] = json!({ "plugin.wasm": sha256_hex(wasm) });
    if let Some((name, bytes)) = logo {
        m["files"][name] = json!(sha256_hex(bytes));
    }
    m
}

/// `plugin.json.sig` as the host decodes it (rule 15): base64 of the ed25519 signature.
pub fn sign(manifest: &[u8], key: &SigningKey) -> String {
    use base64::Engine;
    let sig = key.sign(manifest).to_bytes();
    format!(
        "{}\n",
        base64::engine::general_purpose::STANDARD.encode(sig)
    )
}

/// Store-only, fixed DOS time, no data descriptor or ZIP64: the host's own writer.
pub fn archive(
    manifest: &Value,
    wasm: &[u8],
    logo: Option<(&str, &[u8])>,
    key: Option<&SigningKey>,
) -> Result<Vec<u8>, Error> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|e| e.to_string())?;
    let sig = key.map(|k| sign(&bytes, k));
    let mut entries: Vec<(&str, &[u8])> = vec![("plugin.json", &bytes)];
    if let Some(s) = &sig {
        entries.push(("plugin.json.sig", s.as_bytes()));
    }
    entries.push(("plugin.wasm", wasm));
    if let Some((name, b)) = logo {
        entries.push((name, b));
    }
    Ok(pack(&entries))
}

fn hex32(hex: &str) -> Result<[u8; 32], Error> {
    let hex = hex.trim();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("zz"), 16))
        .collect::<Result<_, _>>()
        .map_err(|_| "the key is not hex")?;
    Ok(bytes.try_into().map_err(|_| "the key is not 32 bytes")?)
}

/// A dev key from 64 hex characters (the 32-byte seed).
pub fn dev_key(hex: &str) -> Result<SigningKey, Error> {
    Ok(SigningKey::from_bytes(&hex32(hex)?))
}

/// A trust key from 64 hex characters (the ed25519 public key the host checks against).
pub fn public_key(hex: &str) -> Result<VerifyingKey, Error> {
    VerifyingKey::from_bytes(&hex32(hex)?).map_err(|e| format!("not an ed25519 public key: {e}"))
}

/// The host's `inspect` and file checks, the size budget and the component's world.
pub fn verify(archive: &[u8], extra_keys: trust::Keys, budget: usize) -> Result<Inspected, Error> {
    let mut keys = trust::official_keys();
    keys.extend(extra_keys);
    let refusal = |r: fliks_plugin_manifest::archive::Refusal| format!("{}: {}", r.code, r.detail);
    let i = inspect(archive, true, &keys).map_err(refusal)?;
    check_files(&i).map_err(refusal)?;
    let wasm = i.archive.get("plugin.wasm").ok_or("no plugin.wasm")?;
    if wasm.len() > budget {
        return Err(format!(
            "plugin.wasm is {} bytes, over the {budget} byte budget",
            wasm.len()
        ));
    }
    check_world(wasm, i.manifest.get("provider").is_some())?;
    let range = i.manifest["fliks"].as_str().unwrap_or_default();
    check_floor(wasm, range)?;
    check_capability_floor(&i.manifest, range)?;
    Ok(i)
}

/// The capabilities a core refuses before the release that reads them, with that release.
const CAPABILITY_FLOORS: [(&str, Release); 5] = [
    ("findByKind", (7, 6, 0)),
    ("topTracks", (7, 7, 0)),
    ("similarArtists", (7, 7, 0)),
    ("trackPopularity", (7, 7, 0)),
    ("trending", (7, 7, 0)),
];

/// A core refuses a manifest declaring a capability before its release: the range must start there.
pub fn check_capability_floor(manifest: &serde_json::Value, range: &str) -> Result<(), Error> {
    let declared: BTreeSet<&str> = manifest["provider"]["kinds"]
        .as_object()
        .into_iter()
        .flat_map(|k| k.values())
        .filter_map(|c| c.as_array())
        .flatten()
        .filter_map(|c| c.as_str())
        .collect();
    let min = fliks_plugin_manifest::manifest::min_fliks_version(range)
        .as_deref()
        .and_then(release);
    for (cap, (major, minor, patch)) in CAPABILITY_FLOORS {
        if declared.contains(cap) && min < Some((major, minor, patch)) {
            return Err(format!(
                "the fliks range {range:?} starts below {major}.{minor}.{patch}, the first core that reads {cap}"
            ));
        }
    }
    Ok(())
}

/// The SDK's WIT and its `plugin` world.
fn sdk_world() -> Result<(wit_parser::Resolve, wit_parser::WorldId), Error> {
    let mut world = wit_parser::Resolve::default();
    let (pkg, _) = world
        .push_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/wit"))
        .map_err(|e| e.to_string())?;
    let w = world
        .select_world(&[pkg], Some("plugin"))
        .map_err(|e| e.to_string())?;
    Ok((world, w))
}

fn component_world(wasm: &[u8]) -> Result<(wit_parser::Resolve, wit_parser::WorldId), Error> {
    use wit_parser::decoding::{DecodedWasm, decode};
    match decode(wasm).map_err(|e| format!("{e:#}"))? {
        DecodedWasm::Component(r, cw) => Ok((r, cw)),
        _ => Err("plugin.wasm is not a component".into()),
    }
}

type Release = (u64, u64, u64);

/// `X.Y.Z`, a pre-release counting as its release (as a `fliks` range matches it).
fn release(v: &str) -> Option<Release> {
    let mut n = v
        .trim()
        .split(['-', '+'])
        .next()?
        .split('.')
        .map(|n| n.parse::<u64>().ok());
    Some((n.next()??, n.next()??, n.next()??))
}

/// The `Since fliks X.Y.Z.` doc line of a WIT function (`plugins.md` WIT section).
fn since(docs: &wit_parser::Docs) -> Option<Release> {
    docs.contents
        .as_deref()?
        .lines()
        .find_map(|l| release(l.strip_prefix("Since fliks ")?.trim_end_matches('.')))
}

/// The highest `Since fliks` release among the functions the component imports, and that function.
fn import_floor(wasm: &[u8]) -> Result<Option<(Release, String)>, Error> {
    use wit_parser::WorldItem;
    let (sdk, w) = sdk_world()?;
    let (r, cw) = component_world(wasm)?;
    let mut floor: Option<(Release, String)> = None;
    for (k, item) in &r.worlds[cw].imports {
        let WorldItem::Interface { id, .. } = item else {
            continue;
        };
        let name = r.name_world_key(k);
        let Some(known) = sdk.worlds[w].imports.iter().find_map(|(sk, si)| match si {
            WorldItem::Interface { id, .. } if sdk.name_world_key(sk) == name => {
                Some(&sdk.interfaces[*id])
            }
            _ => None,
        }) else {
            continue;
        };
        for f in r.interfaces[*id].functions.keys() {
            let Some(v) = known.functions.get(f).and_then(|kf| since(&kf.docs)) else {
                continue;
            };
            if floor.as_ref().is_none_or(|(m, _)| v > *m) {
                floor = Some((v, format!("{name}#{f}")));
            }
        }
    }
    Ok(floor)
}

/// The manifest's `fliks` range starts at or above the release of every imported host function.
pub fn check_floor(wasm: &[u8], range: &str) -> Result<(), Error> {
    let Some(((a, b, c), f)) = import_floor(wasm)? else {
        return Ok(());
    };
    let min = fliks_plugin_manifest::manifest::min_fliks_version(range);
    if min.as_deref().and_then(release) >= Some((a, b, c)) {
        return Ok(());
    }
    Err(format!(
        "the fliks range {range:?} starts below {a}.{b}.{c}, the first core that links {f}"
    ))
}

/// Every import is one of the `plugin` world's; the exports are `guest`, plus `metadata-provider` for a provider.
pub fn check_world(wasm: &[u8], provider: bool) -> Result<(), Error> {
    let (world, w) = sdk_world()?;
    let allowed: BTreeSet<String> = world.worlds[w]
        .imports
        .keys()
        .map(|k| world.name_world_key(k))
        .collect();
    let (r, cw) = component_world(wasm)?;
    let foreign: Vec<String> = r.worlds[cw]
        .imports
        .keys()
        .map(|k| r.name_world_key(k))
        .filter(|n| !allowed.contains(n))
        .collect();
    if !foreign.is_empty() {
        return Err(format!(
            "imports outside the plugin world: {}",
            foreign.join(", ")
        ));
    }
    let exports: BTreeSet<String> = r.worlds[cw]
        .exports
        .keys()
        .map(|k| r.name_world_key(k))
        .collect();
    let mut want = vec!["fliks:plugin/guest@3.0.0"];
    if provider {
        want.push("fliks:plugin/metadata-provider@3.0.0");
    }
    want.sort_unstable();
    // A provider built from the `scene-provider` world also exports `scene`, one from `full-provider` `lyrics-provider`,
    // `image-provider`, `image-source` and, built against 7.6.0 or later, `kind-finder` (7.7.0: `music-discovery`) too.
    let mut with_scene = want.clone();
    with_scene.push("fliks:plugin/scene@3.0.0");
    with_scene.sort_unstable();
    let mut with_lyrics = with_scene.clone();
    with_lyrics.push("fliks:plugin/lyrics-provider@3.0.0");
    with_lyrics.sort_unstable();
    let mut with_images = with_lyrics.clone();
    with_images.push("fliks:plugin/image-provider@3.0.0");
    with_images.sort_unstable();
    let mut with_bytes = with_images.clone();
    with_bytes.push("fliks:plugin/image-source@3.0.0");
    with_bytes.sort_unstable();
    let mut with_kind_finder = with_bytes.clone();
    with_kind_finder.push("fliks:plugin/kind-finder@3.0.0");
    with_kind_finder.sort_unstable();
    let mut with_discovery = with_kind_finder.clone();
    with_discovery.push("fliks:plugin/music-discovery@3.0.0");
    with_discovery.sort_unstable();
    let extended = provider
        && [
            &with_scene,
            &with_lyrics,
            &with_images,
            &with_bytes,
            &with_kind_finder,
            &with_discovery,
        ]
        .iter()
        .any(|w| exports.iter().eq(w.iter()));
    if exports.iter().ne(want.iter()) && !extended {
        return Err(format!(
            "exports {} instead of {}",
            exports.into_iter().collect::<Vec<_>>().join(", "),
            want.join(", ")
        ));
    }
    Ok(())
}

const USAGE: &str = "usage: xtask build|package [<crate dir>] [--key <hex seed file>] [--out <dir>] \
[--max-mib <n>] | verify <archive> [--key <hex public key file>] [--max-mib <n>]";

/// The whole CLI of a plugin repository's thin `cargo xtask` (arguments after the program).
pub fn cli(args: &[String]) -> Result<(), Error> {
    let (cmd, rest) = args.split_first().ok_or(USAGE)?;
    let (mut path, mut key, mut out, mut budget) = (None, None, PathBuf::from("."), MAX_WASM);
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or(USAGE);
        match a.as_str() {
            "--key" => {
                let file = value()?;
                key = Some(std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?);
            }
            "--out" => out = PathBuf::from(value()?),
            "--max-mib" => {
                budget = value()?
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_mul(1 << 20))
                    .ok_or(USAGE)?;
            }
            p if path.is_none() && !p.starts_with("--") => path = Some(PathBuf::from(p)),
            _ => return Err(USAGE.into()),
        }
    }
    let path = path.unwrap_or_else(|| PathBuf::from("."));
    let trusted = |k: VerifyingKey| vec![("dev".to_owned(), k.to_bytes())];
    match cmd.as_str() {
        "build" => {
            println!("{}", Crate::at(&path)?.build()?.display());
        }
        "package" => {
            let key = key.as_deref().map(dev_key).transpose()?;
            let c = Crate::at(&path)?;
            c.build()?;
            let (name, bytes) = c.package(key.as_ref())?;
            let extra = key.map_or_else(Vec::new, |k| trusted(k.verifying_key()));
            verify(&bytes, extra, budget)?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let file = out.join(name);
            std::fs::write(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
            println!("{}", file.display());
        }
        "verify" => {
            let extra = match key.as_deref() {
                Some(k) => trusted(public_key(k)?),
                None => vec![],
            };
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let i = verify(&bytes, extra, budget)?;
            println!("{} {} {}", i.id, i.version, i.signature.as_str());
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_lines_of_the_wit() {
        let (sdk, w) = sdk_world().unwrap();
        let at = |iface: &str, f: &str| {
            let (_, item) = sdk.worlds[w]
                .imports
                .iter()
                .find(|(k, _)| sdk.name_world_key(k) == format!("fliks:plugin/{iface}@3.0.0"))
                .unwrap();
            let wit_parser::WorldItem::Interface { id, .. } = item else {
                panic!("{iface} is not an interface")
            };
            since(&sdk.interfaces[*id].functions[f].docs)
        };
        assert_eq!(at("notify", "notify-users"), Some((7, 1, 0)));
        assert_eq!(at("watched", "watched-set"), Some((7, 4, 0)));
        assert_eq!(at("ratings", "rating-set"), Some((7, 8, 0)));
        assert_eq!(at("watchlist", "watchlist-set"), Some((7, 8, 0)));
        assert_eq!(at("health", "issues-set"), Some((7, 10, 0)));
        assert_eq!(at("host", "library-ingest"), Some((7, 2, 0)));
        assert_eq!(at("host", "releases-score"), Some((7, 2, 0)));
        assert_eq!(at("host", "library-ingest-from"), Some((7, 5, 0)));
        assert_eq!(at("host", "library-ingest-episode-from"), Some((7, 5, 0)));
        assert_eq!(at("host", "config-get"), None);
        assert_eq!(release("7.2.0-rc.1"), Some((7, 2, 0)));
    }

    #[test]
    fn find_by_kind_needs_a_range_from_7_6_0() {
        let m = serde_json::json!({"provider": {"kinds": {"movie": ["findBy", "findByKind"]}}});
        assert!(check_capability_floor(&m, ">=7.4.0 <8.0.0").is_err());
        assert!(check_capability_floor(&m, ">=7.6.0 <8.0.0").is_ok());
        let without = serde_json::json!({"provider": {"kinds": {"movie": ["findBy"]}}});
        assert!(check_capability_floor(&without, ">=7.4.0 <8.0.0").is_ok());
    }

    #[test]
    fn music_discovery_needs_a_range_from_7_7_0() {
        for cap in ["topTracks", "similarArtists", "trackPopularity", "trending"] {
            let m = serde_json::json!({"provider": {"kinds": {"album": ["search", cap]}}});
            assert!(
                check_capability_floor(&m, ">=7.6.0 <8.0.0").is_err(),
                "{cap}"
            );
            assert!(
                check_capability_floor(&m, ">=7.7.0 <8.0.0").is_ok(),
                "{cap}"
            );
        }
    }

    /// Declarations per block (`interface`, `world`, the file itself), comments, whitespace and `use` lines dropped.
    fn declarations(wit: &str) -> std::collections::BTreeMap<String, BTreeSet<String>> {
        let src: String = wit
            .lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join(" ");
        let (mut out, mut stack) = (std::collections::BTreeMap::new(), vec![String::new()]);
        let (mut cur, mut depth) = (String::new(), 0);
        for c in src.chars() {
            match c {
                '{' if depth == 0
                    && ["interface ", "world "]
                        .iter()
                        .any(|k| cur.trim_start().starts_with(k)) =>
                {
                    stack.push(cur.split_whitespace().collect::<Vec<_>>().join(" "));
                    cur.clear();
                    continue;
                }
                '{' => depth += 1,
                '}' if depth == 0 => {
                    stack.pop();
                    cur.clear();
                    continue;
                }
                '}' => depth -= 1,
                _ => {}
            }
            cur.push(c);
            if depth == 0 && (c == ';' || c == '}') {
                let item = cur.split_whitespace().collect::<Vec<_>>().join(" ");
                if !item.starts_with("use ") {
                    out.entry(stack.last().unwrap().clone())
                        .or_insert_with(BTreeSet::new)
                        .insert(item);
                }
                cur.clear();
            }
        }
        out
    }

    /// A released type or function is never changed (`plugins.md`, WIT section): a component built against
    /// the latest release must still link, so every declaration of its WIT stays as it was.
    #[test]
    fn the_latest_release_wit_is_a_subset_of_the_current_one() {
        let git = |args: &[&str]| {
            Command::new("git")
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .args(args)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        };
        let tags = git(&["tag", "--list", "v[0-9]*", "--sort=-v:refname"]).unwrap_or_default();
        let Some(tag) = tags.lines().next() else {
            assert!(
                std::env::var_os("CI").is_none(),
                "CI checks out no release tag (fetch-depth: 0)"
            );
            return;
        };
        let released = git(&["show", &format!("{tag}:./wit/fliks.wit")]).unwrap();
        let current = declarations(include_str!("../wit/fliks.wit"));
        for (block, items) in declarations(&released) {
            for item in items {
                assert!(
                    current.get(&block).is_some_and(|c| c.contains(&item)),
                    "{tag} declares `{item}` in `{block}`: a released declaration changed or went; add a new one instead"
                );
            }
        }
    }
}
