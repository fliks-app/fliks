//! Golden naming vectors (`fixtures/naming`; `BLESS=1` rewrites `expected`) and the rules without a vector.
use crate::common::replay;
use fliks_domain::naming::*;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Special {
    title: Option<String>,
}

impl HasTitle for Special {
    fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

fn data<T: for<'de> Deserialize<'de>>(i: &Value) -> T {
    serde_json::from_value(i["data"].clone()).unwrap()
}

#[test]
fn naming_reproduces_expected() {
    replay("naming", 2340, |i| {
        let s = |k: &str| i[k].as_str().unwrap();
        match s("fn") {
            "getFormats" => {
                let rows: Vec<(String, Option<String>)> = i["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| {
                        (
                            r["key"].as_str().unwrap().into(),
                            r["value"].as_str().map(Into::into),
                        )
                    })
                    .collect();
                json!(formats_from_rows(&rows))
            }
            "applyMovieFormat" => json!(apply_movie_format(s("format"), &data(i))),
            "applySeriesFormat" => json!(apply_series_format(s("format"), &data(i))),
            "applyBookFormat" => json!(apply_book_format(s("format"), &data(i))),
            "applyMovieFolderFormat" => json!(apply_movie_folder_format(s("format"), &data(i))),
            "applySeriesFolderFormat" => json!(apply_series_folder_format(s("format"), &data(i))),
            "applySeasonFolderFormat" => {
                json!(apply_season_folder_format(
                    s("format"),
                    i["data"]["season"].as_i64().unwrap()
                ))
            }
            "extractReleaseGroup" => json!(extract_release_group(s("title"))),
            "parseEpisodeNumbers" => {
                json!(parse_episode_numbers(s("title"), i["filePath"].as_str()))
            }
            "isSpecialFile" => json!(is_special_file(s("path"))),
            _ => {
                let specials: Vec<Special> = serde_json::from_value(i["specials"].clone()).unwrap();
                json!(match_special_by_title(s("filename"), &specials))
            }
        }
    });
}

#[test]
fn dollar_signs_in_titles_are_literal() {
    let f = |t: &str| MovieFolder {
        title: t.into(),
        ..Default::default()
    };
    assert_eq!(
        apply_movie_folder_format("{Movie Title}", &f("Money $$$")),
        "Money $$$"
    );
    assert_eq!(
        apply_movie_folder_format("{Movie Title}", &f("A $& B")),
        "A $& B"
    );
}

#[test]
fn folder_results_are_not_remapped() {
    let f = |t: &str| SeriesFolder {
        series_title: t.into(),
        ..Default::default()
    };
    for t in ["..", "???", "."] {
        let name = apply_series_folder_format("{Series Title}", &f(t));
        assert_eq!(validate_folder_name(&name), Err(FolderNameError::Empty));
    }
    assert_eq!(
        apply_series_folder_format("{Series Title}", &f(" S.H.I.E.L.D. ")),
        "S.H.I.E.L.D"
    );
}

#[test]
fn empty_formats_render_empty() {
    let m = MovieFile {
        title: "T".into(),
        quality: "q".into(),
        ..Default::default()
    };
    assert_eq!(apply_movie_format("", &m), "");
    assert_eq!(
        formats_from_rows(&[("naming_movie_format".into(), Some(String::new()))]).movie,
        ""
    );
}

#[test]
fn setting_keys_are_derived_from_kind_and_scope() {
    use fliks_domain::media::kind::MediaKind;
    let keys: Vec<_> = MediaKind::ALL
        .into_iter()
        .flat_map(|k| Scope::ALL.map(|s| setting_key(k, s)))
        .collect();
    assert_eq!(
        keys,
        [
            Some("naming_movie_format"),
            Some("naming_movie_folder_format"),
            None,
            None,
            None,
            Some("naming_series_format"),
            Some("naming_series_folder_format"),
            Some("naming_season_folder_format"),
            None,
            None,
            Some("naming_book_format"),
            Some("naming_book_folder_format"),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some("naming_track_format"),
            Some("naming_album_folder_format"),
            None,
            Some("naming_artist_folder_format"),
            Some("naming_multi_disc_track_format"),
            None,
            None,
            None,
            None,
            None,
        ]
    );
    let rows = [(
        "naming_season_folder_format".into(),
        Some("S{season}".into()),
    )];
    assert_eq!(formats_from_rows(&rows).season_folder, "S{season}");
}

#[test]
fn folder_name_validator() {
    assert_eq!(validate_folder_name("Show (2020)"), Ok("Show (2020)"));
    assert_eq!(validate_folder_name(""), Err(FolderNameError::Empty));
    assert_eq!(validate_folder_name("."), Err(FolderNameError::Dot));
    assert_eq!(validate_folder_name(".."), Err(FolderNameError::DotDot));
    assert_eq!(validate_folder_name("a/b"), Err(FolderNameError::Separator));
    assert_eq!(
        validate_folder_name("a\\b"),
        Err(FolderNameError::Separator)
    );
    assert_eq!(validate_folder_name("a\0b"), Err(FolderNameError::Nul));
    assert_eq!(validate_folder_name("..."), Ok("..."));
}

#[test]
fn folder_path_validator() {
    assert_eq!(validate_folder_path("Title"), Ok("Title"));
    assert_eq!(
        validate_folder_path("Author/Series/Title"),
        Ok("Author/Series/Title")
    );
    for bad in [
        "", "a//b", "a/", "/a", "a/./b", "a/../b", "..", "a\\b", "a/b\0",
    ] {
        assert!(validate_folder_path(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn episode_numbers_of_anime_and_folder_names() {
    let n = |t: &str, p: Option<&str>| {
        parse_episode_numbers(t, p).map(|n| (n.season, n.episode, n.episode_end))
    };
    assert_eq!(
        n("[Grp] Show 2nd Season #01 (AT-X 1280x720 HEVC AAC)", None),
        Some((2, 1, None))
    );
    assert_eq!(
        n("[Grp] Show 3rd Season - 05 (1080p)", None),
        Some((3, 5, None))
    );
    assert_eq!(n("[Grp] Show S2 - 07 [1080p]", None), Some((2, 7, None)));
    assert_eq!(n("Show Season 2 - 03", None), Some((2, 3, None)));
    assert_eq!(
        n("Show 1920x800 x265", None),
        None,
        "a resolution is no number"
    );
    assert_eq!(n("Show 1440x1080 Episode 04", None), Some((1, 4, None)));
    assert_eq!(n("Show 3x07 Title", None), Some((3, 7, None)));
    assert_eq!(
        n(
            "Show - Episode 05",
            Some("/tv/Show/Season 2/Show - Episode 05.mkv")
        ),
        Some((2, 5, None))
    );
    assert_eq!(
        n("Show #04", Some("C:\\tv\\Show\\Saison 03\\Show #04.mkv")),
        Some((3, 4, None))
    );
    assert_eq!(
        n("Show - S01E05", Some("/tv/Show/Season 2/Show - S01E05.mkv")),
        Some((1, 5, None)),
        "a name stating its season wins over the folder"
    );
    assert!(!is_special_file("Show 1920x0800"));
    let abs =
        parse_episode_numbers("[Grp] Show - 49 (1080p)", Some("/tv/Show/Season 3/x.mkv")).unwrap();
    assert_eq!((abs.season, abs.episode, abs.absolute), (1, 49, true));
}
