//! The write of a provider's release and its group (`docs/spec/music.md` rules 11, 38-40). It deletes no item or
//! credit: what a provider stops listing is flagged `orphanedAt`, and a later hit clears it.
use super::{
    Source, aliases,
    people::{self, Credited},
    works::{self, WorkSpec},
};
use crate::{
    http::AppError,
    images::paths::{Target, Variant},
    ingest::record::file_records,
    media::{
        field_sources::{self, Owner, locked_names},
        items::{edition_of, lock_versions, new_track_item},
        service::{
            announce_flip,
            fields::{Fields, apply, merge_unmatched},
            orphans,
        },
    },
    state::AppState,
};
use axum::http::StatusCode;
use fliks_domain::{
    external_id::Namespace,
    media::{family::Family, kind::MediaKind},
    metadata::{
        field::Field,
        language::Resolved,
        limiter::Priority,
        merge::{FieldOrder, merge},
    },
    music::{
        matcher::{self, LocalTrack, RemoteTrack},
        provider::{Credit, Edition, Track},
    },
};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// How `write_album` writes: which tracks to create, at which priority, and whether the user picked the
/// release by hand (the provider's values then apply, whatever the tags).
#[derive(Clone, Copy)]
pub struct Mode {
    pub create: Create,
    pub prio: Priority,
    pub by_hand: bool,
}

impl Mode {
    pub fn new(create: Create, prio: Priority) -> Self {
        Self {
            create,
            prio,
            by_hand: false,
        }
    }
}

/// What `write_album` did with the media.
#[derive(Debug, PartialEq, Eq)]
pub enum Written {
    Done,
    /// A merged id made the album a duplicate: it was folded into this album.
    Folded(i32),
}

fn credited(c: &Credit) -> Credited {
    Credited {
        name: c.name.clone(),
        mbid: c.id.clone(),
        sort_name: c.sort_name.clone(),
        credited_name: c.credited_name.clone(),
        join_phrase: c.join_phrase.clone(),
        instrument: c.instrument.clone(),
    }
}

/// The poster a provider names: the release's cover, then the group's poster, then the poster of the other
/// providers of the album order, which are asked only when a download fails. A provider's poster never
/// replaces one that did not come from `ns`.
async fn poster(
    st: &AppState,
    media: i32,
    ns: Namespace,
    src: &Source,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<String>, AppError> {
    if field_sources::locked_fields(&st.db, media)
        .await?
        .contains(&Field::PosterUrl)
    {
        return Ok(None);
    }
    if !field_sources::provider_may_write_poster(&st.db, media, Some(ns)).await? {
        return Ok(None);
    }
    let target = Target::media(media, Variant::Poster);
    let group = &src.fetched.album;
    for url in [&src.edition.cover_url, &group.poster_url]
        .into_iter()
        .flatten()
    {
        if let Some(stored) = st.images.download_and_store(url, &target).await {
            return Ok(Some(stored));
        }
    }
    for other in st.metadata.serving(MediaKind::Album) {
        if other == ns {
            continue;
        }
        let Ok(record) = st
            .metadata
            .work(other, MediaKind::Album, &group.external_id, lang, prio)
            .await
        else {
            continue;
        };
        // Only the poster: a provider of images answers the artist's name as its title.
        let url = fliks_domain::music::provider::album(&record)
            .ok()
            .and_then(|a| a.poster_url);
        if let Some(url) = url
            && let Some(stored) = st.images.download_and_store(&url, &target).await
        {
            return Ok(Some(stored));
        }
    }
    Ok(None)
}

/// Writes the release `src` to the album `media` linked to `(ns, asked)`: the fields that are not locked,
/// `album_details`, the album artists, then the release onto the album's edition (`write_release`). A release
/// id other than `asked` is a merge upstream: it moves the id (`aliases`).
pub async fn write_album(
    st: &AppState,
    media: i32,
    ns: Namespace,
    src: &Source,
    asked: &str,
    lang: &Resolved,
    Mode {
        create,
        prio,
        by_hand,
    }: Mode,
) -> Result<Written, AppError> {
    if src.release() != asked {
        match aliases::redirect_album(st, media, asked, src.release()).await? {
            (aliases::Moved::Folded(into), refs) => {
                if let Some(r) = refs {
                    orphans::release(st, r);
                }
                return Ok(Written::Folded(into));
            }
            (aliases::Moved::Renamed | aliases::Moved::Gone | aliases::Moved::Elsewhere, _) => {}
        }
    }
    let stored = poster(st, media, ns, src, lang, prio).await?;
    let curated = match by_hand {
        true => None,
        false => crate::ingest::music::curated(st, media).await,
    };
    let a = &src.fetched.album;
    let mut tx = st.db.begin().await?;
    lock_versions(&mut tx, media).await?;
    let alive: Option<String> =
        sqlx::query_scalar(r#"SELECT type FROM media WHERE id = $1 FOR UPDATE"#)
            .bind(media)
            .fetch_optional(&mut *tx)
            .await?;
    if alive.as_deref() != Some(MediaKind::Album.as_str()) {
        return Ok(Written::Done);
    }
    let locked = field_sources::locked_fields(&mut *tx, media).await?;
    let files = file_records(st, media).await;
    let tagged = files.iter().any(|r| {
        r.get("genres")
            .and_then(Value::as_array)
            .is_some_and(|g| !g.is_empty())
    });
    let mut provided = Map::new();
    for (k, v) in [
        ("title", Some(Value::from(a.title.clone()))),
        ("overview", a.overview.clone().map(Value::from)),
        ("year", a.year.map(Value::from)),
        ("posterUrl", stored.map(Value::from)),
        (
            "genres",
            Some(a.genres.clone())
                .filter(|g| !g.is_empty() && !tagged)
                .map(Value::from),
        ),
    ] {
        if let Some(v) = v {
            provided.insert(k.into(), v);
        }
    }
    let mut records = vec![(ns, provided)];
    records.extend(files.into_iter().map(|r| (Namespace::FILE, r)));
    // The files of a curated album speak first: their title and year outrank the provider's.
    let first: &[Namespace] = if curated.is_some() {
        &[Namespace::FILE, ns]
    } else {
        &[ns]
    };
    let (merged, provenance) = merge(&records, &FieldOrder::new(MediaKind::Album, first), &locked);
    apply(&mut tx, media, &Fields::from_map(MediaKind::Album, &merged)).await?;
    field_sources::merge_field_sources(&mut tx, media, &provenance).await?;
    sqlx::query(
        r#"INSERT INTO album_details ("mediaId", "primaryType", "secondaryTypes",
             "isCompilation", popularity, "releaseGroupMbid", "orphanedAt")
           VALUES ($1, $2, $3, $4, $5, $6::uuid, NULL)
           ON CONFLICT ("mediaId") DO UPDATE SET
             "releaseGroupMbid" = EXCLUDED."releaseGroupMbid",
             "primaryType" = COALESCE(EXCLUDED."primaryType", album_details."primaryType"),
             "secondaryTypes" = EXCLUDED."secondaryTypes",
             "isCompilation" = EXCLUDED."isCompilation",
             popularity = COALESCE(EXCLUDED.popularity, album_details.popularity),
             "orphanedAt" = NULL"#,
    )
    .bind(media)
    .bind(a.primary_type)
    .bind(&a.secondary_types)
    .bind(a.is_compilation)
    .bind(a.popularity)
    .bind(&a.external_id)
    .execute(&mut *tx)
    .await?;
    if !curated.as_ref().is_some_and(|c| c.first_release) {
        set_first_release(&mut tx, media, a.first_release_date).await?;
    }
    let line = if src.edition.artists.is_empty() {
        &a.artists
    } else {
        &src.edition.artists
    };
    let mut artists: Vec<Credited> = line.iter().map(credited).collect();
    if a.is_compilation && artists.is_empty() {
        artists = vec![people::various_artists()];
    }
    let credited_by_files = curated.is_some()
        && sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (SELECT 1 FROM media_credits
                 WHERE "mediaId" = $1 AND role = 'artist' AND "editionId" IS NULL)"#,
        )
        .bind(media)
        .fetch_one(&mut *tx)
        .await?;
    if credited_by_files {
        people::attach_album_artist_ids(&mut tx, media, &artists).await?;
    } else {
        people::replace_album_artists(&mut tx, media, &artists).await?;
    }
    tx.commit().await?;
    write_release(st, media, &src.edition, (create, curated.is_some())).await?;
    Ok(Written::Done)
}

/// The album's first release date: its title-level `release` row; `None` keeps the one it has.
pub(crate) async fn set_first_release(
    c: &mut sqlx::PgConnection,
    media: i32,
    date: Option<chrono::NaiveDate>,
) -> sqlx::Result<()> {
    let Some(date) = date else { return Ok(()) };
    sqlx::query(
        r#"INSERT INTO media_release_dates ("mediaId", "editionId", kind, date) VALUES ($1, NULL, 'release', $2)
           ON CONFLICT ("mediaId", "editionId", kind) DO UPDATE SET date = EXCLUDED.date"#,
    )
    .bind(media)
    .bind(date)
    .execute(c)
    .await
    .map(drop)
}

struct Held {
    item: i32,
    local: LocalTrack,
    release_track: Option<String>,
}

fn remote_track(t: &Track) -> RemoteTrack {
    RemoteTrack {
        title: t.title.clone(),
        artist: t
            .credits
            .iter()
            .filter(|c| c.role == "artist")
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        disc: Some(t.disc_number),
        number: t.number,
        duration_ms: t.duration_ms,
        recording: t.recording_id.clone(),
        isrc: t.isrc.clone(),
    }
}

/// The track of `tracks` each item is, by its release track id, then its recording id, then the distance
/// of the rest; an item that no track is near stays `None`.
fn pair(held: &[Held], tracks: &[Track]) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = vec![None; held.len()];
    let mut taken = HashSet::new();
    for (i, h) in held.iter().enumerate() {
        let id = h.release_track.as_deref();
        if let Some(j) = id.and_then(|id| {
            tracks
                .iter()
                .position(|t| t.release_track_id.as_deref() == Some(id))
        }) && taken.insert(j)
        {
            out[i] = Some(j);
        }
    }
    for (i, h) in held.iter().enumerate() {
        if out[i].is_some() {
            continue;
        }
        let id = h.local.recording.as_deref();
        if let Some(j) = id.and_then(|id| {
            tracks
                .iter()
                .enumerate()
                .position(|(j, t)| !taken.contains(&j) && t.recording_id.as_deref() == Some(id))
        }) {
            taken.insert(j);
            out[i] = Some(j);
        }
    }
    let rows: Vec<usize> = (0..held.len()).filter(|i| out[*i].is_none()).collect();
    let cols: Vec<usize> = (0..tracks.len()).filter(|j| !taken.contains(j)).collect();
    let remote: Vec<RemoteTrack> = cols.iter().map(|j| remote_track(&tracks[*j])).collect();
    let cost: Vec<Vec<f64>> = rows
        .iter()
        .map(|i| {
            remote
                .iter()
                .map(|r| matcher::track_distance(&held[*i].local, r))
                .collect()
        })
        .collect();
    for (r, assigned) in matcher::assign(&cost).into_iter().enumerate() {
        if let Some(c) = assigned.filter(|c| cost[r][*c] <= NEAR) {
            out[rows[r]] = Some(cols[c]);
        }
    }
    out
}

/// A track further than this from every remaining item is a track the files do not have.
const NEAR: f64 = 0.5;

/// Credits of a track by role, the artists of the line first.
fn credit_roles(t: &Track) -> Vec<(&'static str, Vec<Credited>)> {
    let mut out = vec![];
    for role in fliks_domain::music::provider::CREDIT_ROLES {
        let list: Vec<Credited> = t
            .credits
            .iter()
            .filter(|c| c.role == role)
            .map(credited)
            .collect();
        if !list.is_empty() {
            out.push((role, list));
        }
    }
    out
}

fn work_specs(t: &Track) -> Vec<WorkSpec> {
    t.works
        .iter()
        .map(|w| WorkSpec {
            mbid: w.external_id.clone(),
            title: w.title.clone(),
            parent_mbid: w.parent_id.clone(),
            parent_title: w.parent_title.clone(),
            composer: w.composer.as_ref().map(credited),
        })
        .collect()
}

/// `curated`: the tags of the track's file hold its title, numbers and artists, which `t` fills only when blank.
async fn write_track(
    tx: &mut sqlx::PgConnection,
    item: i32,
    t: &Track,
    curated: bool,
) -> Result<(), AppError> {
    let locked = locked_names(&mut *tx, Owner::Item, item).await?;
    let held = |f: &str| locked.iter().any(|l| l == f);
    sqlx::query(
        r#"UPDATE items SET title = $2 WHERE id = $1 AND NOT ($3 OR ($4 AND title <> ''))"#,
    )
    .bind(item)
    .bind(&t.title)
    .bind(held("title"))
    .bind(curated)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"UPDATE track_details SET position = $2,
             "discNumber" = CASE WHEN $15 OR ($17 AND "discNumber" IS NOT NULL) THEN "discNumber" ELSE $3 END, "discTitle" = COALESCE($4, "discTitle"),
             "trackNumber" = CASE WHEN $16 OR ($17 AND "trackNumber" IS NOT NULL) THEN "trackNumber"
                                  ELSE COALESCE($5, "trackNumber") END,
             label = COALESCE($6, label),
             "recordingMbid" = COALESCE($7::uuid, "recordingMbid"),
             "releaseTrackMbid" = COALESCE($8::uuid, "releaseTrackMbid"), isrc = COALESCE($9, isrc),
             "durationMs" = COALESCE("durationMs", $10), explicit = $11, gain = COALESCE(gain, $12),
             peak = COALESCE(peak, $13), popularity = COALESCE($14, popularity), "orphanedAt" = NULL
           WHERE "itemId" = $1"#,
    )
    .bind(item)
    .bind(t.position)
    .bind(t.disc_number)
    .bind(&t.disc_title)
    .bind(t.number)
    .bind(&t.label)
    .bind(&t.recording_id)
    .bind(&t.release_track_id)
    .bind(&t.isrc)
    .bind(t.duration_ms)
    .bind(t.explicit)
    .bind(t.gain.map(|g| g as f32))
    .bind(t.peak.map(|g| g as f32))
    .bind(t.popularity)
    .bind(held("discNumber"))
    .bind(held("trackNumber"))
    .bind(curated)
    .execute(&mut *tx)
    .await?;
    for (role, list) in credit_roles(t) {
        if role == "artist" && (held("artists") || curated) {
            continue;
        }
        people::replace_track_credits(tx, item, role, &list).await?;
    }
    works::set_track_works(tx, item, &work_specs(t)).await?;
    Ok(())
}

/// Which of a release's tracks that the edition lacks `write_release` creates.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Create {
    No,
    /// Monitored as the album is.
    AsAlbum,
    /// Unmonitored: the tracks are wanted one by one.
    Unmonitored,
}

/// Writes the release `ed` to the album's edition: its facts, and its tracklist onto the tracks the files
/// made (matched by id, then by distance). A track the files do not have is created as `create` says; a track
/// of the edition that the release does not list is flagged.
async fn write_release(
    st: &AppState,
    media: i32,
    ed: &Edition,
    (create, curated): (Create, bool),
) -> Result<usize, AppError> {
    let mut tx = st.db.begin().await?;
    lock_versions(&mut tx, media).await?;
    // Read before the orphaning below, which can flip the album: new tracks follow what the user left.
    let alive: Option<bool> = sqlx::query_scalar(
        r#"SELECT monitored FROM media WHERE id = $1 AND type = 'album' FOR UPDATE"#,
    )
    .bind(media)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(album_on) = alive else {
        return Ok(0);
    };
    let edition = edition_of(&mut tx, media, Family::Audio).await?;
    let r = &ed.release;
    sqlx::query(
        r#"UPDATE editions SET country = COALESCE($2, country), status = COALESCE($3, status),
             media = COALESCE($4, media), barcode = COALESCE($5, barcode),
             "catalogNumber" = COALESCE($6, "catalogNumber"), publisher = COALESCE($7, publisher),
             "trackCount" = COALESCE($8, $9), "discCount" = COALESCE($10, "discCount"),
             "albumGain" = COALESCE($11, "albumGain"), "albumPeak" = COALESCE($12, "albumPeak"),
             language = COALESCE(language, $13),
             title = NULLIF($14, (SELECT title FROM media WHERE id = $15)), disambiguation = $16
           WHERE id = $1"#,
    )
    .bind(edition)
    .bind(&r.country)
    .bind(r.status)
    .bind(r.media)
    .bind(&r.barcode)
    .bind(&r.catalog_number)
    .bind(&r.label)
    .bind(r.track_count)
    .bind(ed.tracks.len() as i32)
    .bind(r.disc_count)
    .bind(ed.album_gain.map(|g| g as f32))
    .bind(ed.album_peak.map(|g| g as f32))
    .bind(&ed.language)
    .bind(&r.title)
    .bind(media)
    .bind(&r.disambiguation)
    .execute(&mut *tx)
    .await?;
    if let Some(d) = r.release_date {
        sqlx::query(
            r#"INSERT INTO media_release_dates ("mediaId", "editionId", kind, date) VALUES ($1, $2, 'release', $3)
               ON CONFLICT ("mediaId", "editionId", kind) DO UPDATE SET date = EXCLUDED.date"#,
        )
        .bind(media)
        .bind(edition)
        .bind(d)
        .execute(&mut *tx)
        .await?;
    }

    type Row = (
        i32,
        Option<String>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<String>,
    );
    let rows: Vec<Row> =
        sqlx::query_as(
            r#"SELECT i.id, i.title, td."discNumber", td."trackNumber", td."recordingMbid"::text,
                      td."releaseTrackMbid"::text, td."durationMs",
                      (SELECT string_agg(p.name, ', ' ORDER BY c.position) FROM item_credits c
                         JOIN persons p ON p.id = c."personId" WHERE c."itemId" = i.id AND c.role = 'artist')
               FROM items i JOIN track_details td ON td."itemId" = i.id
               WHERE i."editionId" = $1 ORDER BY i.id"#,
        )
        .bind(edition)
        .fetch_all(&mut *tx)
        .await?;
    let held: Vec<Held> = rows
        .into_iter()
        .map(
            |(item, title, disc, number, recording, release_track, duration, artist)| Held {
                item,
                release_track,
                local: LocalTrack {
                    title: title.unwrap_or_default(),
                    artist: artist.unwrap_or_default(),
                    disc,
                    number,
                    duration_ms: duration,
                    recording,
                    isrc: None,
                },
            },
        )
        .collect();
    let paired = pair(&held, &ed.tracks);
    let mut used = HashSet::new();
    for (h, p) in held.iter().zip(&paired) {
        match p {
            Some(j) => {
                used.insert(*j);
                write_track(&mut tx, h.item, &ed.tracks[*j], curated).await?;
            }
            None => {
                sqlx::query(r#"UPDATE track_details SET "orphanedAt" = COALESCE("orphanedAt", now()) WHERE "itemId" = $1"#)
                    .bind(h.item)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    let mut created = 0;
    if create != Create::No {
        for t in ed
            .tracks
            .iter()
            .enumerate()
            .filter(|(j, _)| !used.contains(j))
            .map(|(_, t)| t)
        {
            let item = new_track_item(
                &mut tx,
                (media, edition),
                Some(&t.title),
                create == Create::AsAlbum && album_on,
            )
            .await?;
            sqlx::query(
                r#"INSERT INTO track_details ("itemId", "mediaId", position) VALUES ($1, $2, $3)"#,
            )
            .bind(item)
            .bind(media)
            .bind(t.position)
            .execute(&mut *tx)
            .await?;
            write_track(&mut tx, item, t, false).await?;
            created += 1;
        }
    }
    tx.commit().await?;
    announce_flip(st, media, Some(album_on)).await?;
    Ok(created)
}

/// The id the album is linked to, if any.
async fn linked(st: &AppState, media: i32) -> Result<Option<String>, AppError> {
    Ok(sqlx::query_scalar(
        r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1 AND kind = 'album' AND provider = 'musicbrainz'"#,
    )
    .bind(media)
    .fetch_optional(&st.db)
    .await?)
}

async fn orphan_album(st: &AppState, media: i32) -> Result<(), AppError> {
    sqlx::query(
        r#"INSERT INTO album_details ("mediaId", "orphanedAt") VALUES ($1, now())
           ON CONFLICT ("mediaId") DO UPDATE SET "orphanedAt" = COALESCE(album_details."orphanedAt", now())"#,
    )
    .bind(media)
    .execute(&st.db)
    .await?;
    Ok(())
}

/// Reads the provider the album is linked to again and writes it (rule 38); `false` when the album holds no
/// id, its files are merged alone then. A release or a release group the provider no longer knows flags the
/// album; an outage fails the refresh and changes nothing.
pub async fn refresh(st: &AppState, media: i32, prio: Priority) -> Result<bool, AppError> {
    let Some(id) = linked(st, media).await? else {
        merge_unmatched(st, media).await?;
        return Ok(false);
    };
    let ns = Namespace::MUSICBRAINZ;
    let library: Option<i32> = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(media)
        .fetch_optional(&st.db)
        .await?
        .flatten();
    let lang = match library {
        Some(l) => crate::metadata::library_language(st, l).await?,
        None => st.metadata.lang.resolve(None).await?,
    };
    let missing = |e: &AppError| e.status() == StatusCode::NOT_FOUND;
    let edition = match super::fetch_edition(st, ns, &id, &lang, prio).await {
        Ok(e) => e,
        Err(e) if missing(&e) => {
            orphan_album(st, media).await?;
            return Ok(true);
        }
        Err(e) => return Err(e),
    };
    let stored: Option<String> = sqlx::query_scalar(
        r#"SELECT "releaseGroupMbid"::text FROM album_details WHERE "mediaId" = $1"#,
    )
    .bind(media)
    .fetch_optional(&st.db)
    .await?
    .flatten();
    let group = edition
        .release_group_id
        .clone()
        .or(stored)
        .ok_or_else(|| super::malformed(ns, "the release names no release group"))?;
    let fetched = match super::fetch(st, ns, &group, &lang, prio).await {
        Ok(f) => f,
        Err(e) if missing(&e) => {
            orphan_album(st, media).await?;
            return Ok(true);
        }
        Err(e) => return Err(e),
    };
    // An album with files never gets tracks made for it: they would double the ones its files did not pair with.
    let filed: bool =
        sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM item_parts WHERE "mediaId" = $1)"#)
            .bind(media)
            .fetch_one(&st.db)
            .await?;
    let create = if filed { Create::No } else { Create::AsAlbum };
    let src = Source { fetched, edition };
    write_album(st, media, ns, &src, &id, &lang, Mode::new(create, prio)).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::music::want::tests::{STD, fake, import, state};
    use crate::sync::MutexExt;
    use serde_json::json;

    const OTHER: &str = "a0000000-0000-4000-8000-000000000009";

    #[sqlx::test(migrations = false)]
    async fn a_release_that_orphans_every_track_keeps_the_album_monitored(db: sqlx::PgPool) {
        let f = fake();
        f.editions.lock_clean().insert(
            OTHER.into(),
            json!({"externalId": OTHER, "releaseGroupId": crate::metadata::music::tests::GROUP,
                   "title": "Alpha", "country": "GB", "status": "official", "media": "cd", "trackCount": 2,
                   "tracks": [
                     {"title": "Foo", "discNumber": 1, "position": 1, "number": 1, "durationMs": 50000,
                      "recordingId": "b0000000-0000-4000-8000-0000000000a1"},
                     {"title": "Bar", "discNumber": 1, "position": 2, "number": 2, "durationMs": 40000,
                      "recordingId": "b0000000-0000-4000-8000-0000000000a2"}]}),
        );
        let st = state(&db, f).await;
        let media = import(&st, STD).await;
        let lang = st.metadata.lang.resolve(None).await.unwrap();
        let edition = crate::metadata::music::fetch_edition(
            &st,
            Namespace::MUSICBRAINZ,
            OTHER,
            &lang,
            Priority::Interactive,
        )
        .await
        .unwrap();
        write_release(&st, media, &edition, (Create::AsAlbum, false))
            .await
            .unwrap();
        let live: Vec<bool> = sqlx::query_scalar(
            r#"SELECT i.monitored FROM items i JOIN track_details td ON td."itemId" = i.id
               WHERE i."mediaId" = $1 AND td."orphanedAt" IS NULL"#,
        )
        .bind(media)
        .fetch_all(&db)
        .await
        .unwrap();
        let (orphans, flag): (i64, bool) = sqlx::query_as(
            r#"SELECT (SELECT count(*) FROM track_details WHERE "mediaId" = $1 AND "orphanedAt" IS NOT NULL),
                      monitored FROM media WHERE id = $1"#,
        )
        .bind(media)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(orphans, 3, "the old tracks are left out");
        assert_eq!(
            live,
            [true, true],
            "the new tracks follow the album as it was"
        );
        assert!(flag);
    }
}
