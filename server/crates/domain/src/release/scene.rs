//! Scene to aired numbering of a series (`docs/spec/scene-numbering.md`).
use crate::release::parsing::season_episode::ParsedSeasonEpisode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub scene_season: i64,
    pub scene_episode: i64,
    pub season: i64,
    pub episode: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SceneMap {
    pub entries: Vec<Entry>,
    /// The library's episodes in absolute order (absolute 1 first), for anime names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub absolute: Vec<(i64, i64)>,
}

/// An episode of an episode list, with its first air date (`YYYY-MM-DD`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dated {
    pub season: i64,
    pub episode: i64,
    pub air_date: Option<String>,
}

/// TVDB to library numbering, paired by air date: the episodes of one date in number order, a
/// date whose two sides list different counts pairs nothing.
fn bridge(tvdb: &[Dated], library: &[Dated]) -> BTreeMap<(i64, i64), (i64, i64)> {
    let by_date = |eps: &[Dated]| {
        let mut out: BTreeMap<String, BTreeSet<(i64, i64)>> = BTreeMap::new();
        for e in eps.iter().filter(|e| e.season > 0) {
            if let Some(d) = e.air_date.as_deref().filter(|d| !d.is_empty()) {
                out.entry(d.to_owned())
                    .or_default()
                    .insert((e.season, e.episode));
            }
        }
        out
    };
    let lib = by_date(library);
    let mut out = BTreeMap::new();
    for (date, eps) in by_date(tvdb) {
        if let Some(held) = lib.get(&date).filter(|h| h.len() == eps.len()) {
            out.extend(eps.into_iter().zip(held.iter().copied()));
        }
    }
    out
}

impl Entry {
    fn scene(&self) -> (i64, i64) {
        (self.scene_season, self.scene_episode)
    }

    fn aired(&self) -> (i64, i64) {
        (self.season, self.episode)
    }
}

impl SceneMap {
    /// `self` (scene to TVDB numbering) continued into a library numbered otherwise, through the
    /// air dates of both episode lists; `None` unless some TVDB episode sits in another library season.
    pub fn through_air_dates(&self, tvdb: &[Dated], library: &[Dated]) -> Option<SceneMap> {
        let bridge = bridge(tvdb, library);
        if bridge.iter().all(|(t, l)| t.0 == l.0) {
            return None;
        }
        let to_library = |e: &Entry| bridge.get(&e.aired()).copied().unwrap_or(e.aired());
        let scene: BTreeSet<(i64, i64)> = self.entries.iter().map(Entry::scene).collect();
        let entry = |(scene_season, scene_episode), (season, episode)| Entry {
            scene_season,
            scene_episode,
            season,
            episode,
        };
        let mut entries: Vec<Entry> = self
            .entries
            .iter()
            .map(|e| entry(e.scene(), to_library(e)))
            .collect();
        entries.extend(
            bridge
                .iter()
                .filter(|(t, _)| !scene.contains(t))
                .map(|(t, l)| entry(*t, *l)),
        );
        Some(SceneMap {
            entries,
            absolute: self.absolute.clone(),
        })
    }

    /// The absolute number of a library episode.
    pub fn absolute_of(&self, season: i64, episode: i64) -> Option<i64> {
        let i = self.absolute.iter().position(|e| *e == (season, episode))?;
        Some(i as i64 + 1)
    }

    /// Episodes per aired season, season 0 left out.
    fn aired_episodes(&self) -> BTreeMap<i64, BTreeSet<i64>> {
        let mut out: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
        for e in self.entries.iter().filter(|e| e.season > 0) {
            out.entry(e.season).or_default().insert(e.episode);
        }
        out
    }

    /// Whether the library has the episode counts of the aired seasons the mapping renumbers; the
    /// last mapped season may hold more episodes than the mapping lists so far.
    pub fn fits(&self, library: &BTreeMap<i64, i64>) -> bool {
        let aired = self.aired_episodes();
        let last = aired.keys().next_back().copied();
        let renumbered: BTreeSet<i64> = self
            .entries
            .iter()
            .filter(|e| e.season > 0 && e.scene() != e.aired())
            .map(|e| e.season)
            .collect();
        renumbered.iter().all(|s| {
            let (mapped, held) = (aired[s].len() as i64, library.get(s));
            held == Some(&mapped) || (Some(*s) == last && held.is_some_and(|h| *h > mapped))
        })
    }

    /// The aired season and episodes of a scene episode: no entry keeps the number, a scene
    /// episode mapped to consecutive episodes of one season is that range, any other split of
    /// it has no reading.
    pub fn aired(&self, season: i64, episode: i64) -> Option<(i64, i64, i64)> {
        if season == 0 {
            return Some((season, episode, episode));
        }
        let to: BTreeSet<_> = self
            .entries
            .iter()
            .filter(|e| e.scene() == (season, episode))
            .map(Entry::aired)
            .collect();
        let (Some(&(s, lo)), Some(&(_, hi))) = (to.first(), to.last()) else {
            return Some((season, episode, episode));
        };
        let one_season = to.iter().all(|(es, _)| *es == s);
        let consecutive = hi - lo + 1 == to.len() as i64;
        (one_season && consecutive).then_some((s, lo, hi))
    }

    /// The scene units to search for an aired season or episode; none known searches itself.
    pub fn scene_units(&self, season: i64, episode: Option<i64>) -> Vec<(i64, Option<i64>)> {
        if season == 0 {
            return vec![(season, episode)];
        }
        let hits = self
            .entries
            .iter()
            .filter(|e| e.season == season && episode.is_none_or(|n| e.episode == n));
        let units: BTreeSet<_> = hits
            .map(|e| (e.scene_season, episode.map(|_| e.scene_episode)))
            .collect();
        if units.is_empty() {
            vec![(season, episode)]
        } else {
            units.into_iter().collect()
        }
    }

    /// A parse of a release or file name in scene numbering, as aired numbering; none when it
    /// covers a scene number the mapping gives two aired targets.
    /// The scene numbers of special `episode` that name a real scene episode.
    pub fn special_scene_units(&self, episode: i64) -> Vec<(i64, i64)> {
        self.entries
            .iter()
            .filter(|e| e.season == 0 && e.episode == episode)
            .filter(|e| e.scene_season > 0 && e.scene_episode > 0)
            .map(Entry::scene)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn translate(&self, p: &ParsedSeasonEpisode) -> Option<ParsedSeasonEpisode> {
        if let (None, Some(n)) = (p.season, p.absolute) {
            let at = usize::try_from(n - 1)
                .ok()
                .and_then(|i| self.absolute.get(i));
            return Some(match at {
                Some(&(season, episode)) => ParsedSeasonEpisode {
                    season: Some(season),
                    episode: Some(episode),
                    ..p.clone()
                },
                None => p.clone(),
            });
        }
        let Some(season) = p.season.filter(|s| *s > 0) else {
            return Some(p.clone());
        };
        let out = |season, episode, full, season_end, episode_end| {
            Some(ParsedSeasonEpisode {
                season: Some(season),
                episode,
                is_full_season: full,
                season_end,
                episode_end,
                is_complete_series: p.is_complete_series,
                absolute: p.absolute,
            })
        };
        if let Some(episode) = p.episode {
            let last = p.episode_end.unwrap_or(episode);
            let mut reads = vec![];
            for n in episode..=last {
                reads.push(self.aired(season, n)?);
            }
            let (s, lo, mut hi) = reads[0];
            for (rs, _, rhi) in &reads[1..] {
                if *rs == s {
                    hi = hi.max(*rhi);
                }
            }
            return out(s, Some(lo), false, None, (hi > lo).then_some(hi));
        }
        let aired = self.aired_episodes();
        let mut covered: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
        let mut unmapped = BTreeSet::new();
        for scene in season..=p.season_end.unwrap_or(season) {
            let mut seen = false;
            for e in self.entries.iter().filter(|e| e.scene_season == scene) {
                self.aired(e.scene_season, e.scene_episode)?;
                covered.entry(e.season).or_default().insert(e.episode);
                seen = true;
            }
            if !seen {
                unmapped.insert(scene);
            }
        }
        let partial = covered
            .iter()
            .find(|(s, eps)| aired.get(s).is_some_and(|all| !all.is_subset(eps)));
        if let Some((s, eps)) = partial {
            let (lo, hi) = (eps.first().copied(), eps.last().copied());
            return out(*s, lo, false, None, hi.filter(|h| Some(*h) > lo));
        }
        let mut seasons: BTreeSet<i64> = covered.keys().copied().chain(unmapped).collect();
        if seasons.iter().any(|s| *s > 0) {
            seasons.remove(&0);
        }
        let (lo, hi) = (seasons.first().copied(), seasons.last().copied());
        out(
            lo.unwrap_or(season),
            None,
            true,
            hi.filter(|h| Some(*h) > lo),
            None,
        )
    }
}
