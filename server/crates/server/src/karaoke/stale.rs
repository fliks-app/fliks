//! What made a karaoke result and when it is outdated (`docs/spec/karaoke.md` rule 12a).
use fliks_engine_core::api::{JobRevisions, MelodyAnalysis, ModelInfo, ModelKind, ModelsResponse};
use serde::{Deserialize, Serialize};

/// The model, its version and the engine's revision of the job kind that made a result.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub model: String,
    pub version: String,
    pub revision: u32,
}

impl Stamp {
    /// What a job naming `m` makes today.
    pub fn current(m: &ModelInfo, revision: u32) -> Self {
        Self {
            model: m.id.clone(),
            version: version_of(m).to_owned(),
            revision,
        }
    }

    /// Made by another model, another version of it or an older revision than `want`
    /// (`store::unprepared` holds the same test in SQL).
    pub fn stale(&self, want: &Self) -> bool {
        self.model != want.model || self.version != want.version || self.revision < want.revision
    }
}

/// The version a job runs: the one on disk, which an outdated model keeps until its update.
pub fn version_of(m: &ModelInfo) -> &str {
    m.installed_version.as_deref().unwrap_or(&m.version)
}

/// A file's stems: what made them and the SHA-256 of the decoded audio they were made from.
pub struct Stems<'a> {
    pub by: Stamp,
    pub audio: Option<&'a str>,
}

impl Stems<'_> {
    /// [`Stamp::stale`], or made from other audio than the file's `audio` now (unknown on either side included).
    pub fn stale(&self, want: &Stamp, audio: Option<&str>) -> bool {
        self.by.stale(want) || self.audio.is_none() || self.audio != audio
    }
}

/// A lyrics step's result read vocals of other audio than the vocals stem holds now; unknown on
/// either side (a result made before the identity, an imported stem) is not.
pub fn audio_stale(made: Option<&str>, vocals: Option<&str>) -> bool {
    made.zip(vocals).is_some_and(|(m, v)| m != v)
}

/// `lyrics."alignedBy"` of a generated row, and the rejection of rule 18 in the same form.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Aligned {
    #[serde(flatten)]
    pub by: Stamp,
    /// Digest of the lines the aligner timed.
    pub text: String,
    pub matched: f64,
    /// Why the recogniser placed the words instead of the named CTC model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    /// `audioSha256` of the vocals stem it read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
}

impl Aligned {
    pub fn stale(&self, want: &Stamp, text: &str, vocals: Option<&str>) -> bool {
        self.by.stale(want) || self.text != text || audio_stale(self.audio.as_deref(), vocals)
    }
}

/// `lyrics."pitchedBy"`: the `Melody` that wrote the row's pitch, with its analysis of the song.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pitched {
    #[serde(flatten)]
    pub by: Stamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<MelodyAnalysis>,
    /// `audioSha256` of the vocals stem it read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
}

impl Pitched {
    pub fn stale(&self, want: &Stamp, vocals: Option<&str>) -> bool {
        self.by.stale(want) || audio_stale(self.audio.as_deref(), vocals)
    }
}

/// The stamps a new run would write, per step; `None` where no model of the kind is installed.
pub struct Wants {
    pub separate: Option<Stamp>,
    pub melody: Option<Stamp>,
    pub align_revision: u32,
}

impl Wants {
    pub fn of(models: &ModelsResponse) -> Self {
        let JobRevisions {
            separate,
            align,
            melody,
        } = models.revisions;
        let pick =
            |k, rev| super::run::installed_model(&models.models, k).map(|m| Stamp::current(m, rev));
        Self {
            separate: pick(ModelKind::Separation, separate),
            melody: pick(ModelKind::Melody, melody),
            align_revision: align,
        }
    }
}

/// The steps of a track whose result is outdated.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Stages {
    pub separate: bool,
    pub align: bool,
    pub melody: bool,
}

impl Stages {
    pub fn any(self) -> bool {
        self.separate || self.align || self.melody
    }

    pub fn names(self) -> Vec<&'static str> {
        [
            (self.separate, "separate"),
            (self.align, "align"),
            (self.melody, "melody"),
        ]
        .into_iter()
        .filter_map(|(on, n)| on.then_some(n))
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(model: &str, version: &str, revision: u32) -> Stamp {
        Stamp {
            model: model.into(),
            version: version.into(),
            revision,
        }
    }

    #[test]
    fn a_result_is_stale_for_another_model_version_or_an_older_revision() {
        let want = s("m", "2", 2);
        assert!(!s("m", "2", 2).stale(&want));
        assert!(
            !s("m", "2", 3).stale(&want),
            "a newer revision is not redone"
        );
        assert!(s("m", "2", 1).stale(&want));
        assert!(s("m", "1", 2).stale(&want));
        assert!(s("n", "2", 2).stale(&want));
        let a = Aligned {
            by: s("m", "2", 2),
            text: "ab".into(),
            matched: 0.9,
            fallback: None,
            audio: Some("a".into()),
        };
        assert!(!a.stale(&want, "ab", Some("a")));
        assert!(a.stale(&want, "cd", Some("a")), "the source text changed");
        assert!(a.stale(&want, "ab", Some("b")), "a new recording");
        assert!(!a.stale(&want, "ab", None), "an imported vocals stem");
        let old = Aligned { audio: None, ..a };
        assert!(
            !old.stale(&want, "ab", Some("b")),
            "made before the identity"
        );
    }

    #[test]
    fn stems_are_stale_once_the_file_audio_differs_or_is_unknown() {
        let want = s("m", "2", 2);
        let stems = |audio| Stems {
            by: s("m", "2", 2),
            audio,
        };
        assert!(!stems(Some("a")).stale(&want, Some("a")), "a tag edit");
        assert!(stems(Some("a")).stale(&want, Some("b")), "other audio");
        assert!(stems(Some("a")).stale(&want, None), "not hashed again");
        assert!(stems(None).stale(&want, Some("a")), "made before the hash");
    }

    #[test]
    fn an_outdated_model_runs_its_installed_version() {
        let mut m: ModelInfo = serde_json::from_value(serde_json::json!({
            "id": "m", "kind": "separation", "name": "m", "version": "3", "default": true,
            "state": "installed", "languages": [], "files": [], "downloadedBytes": 0,
            "homepage": "", "sizeBytes": 0, "diskBytes": 0, "outdated": true, "verifying": false,
            "installedVersion": "2", "licence": {"name": "l", "text": "t", "clear": true}
        }))
        .unwrap();
        assert_eq!(Stamp::current(&m, 2), s("m", "2", 2));
        m.installed_version = None;
        assert_eq!(version_of(&m), "3");
    }
}
