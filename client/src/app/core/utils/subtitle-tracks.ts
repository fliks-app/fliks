import { isImageBasedSubtitleCodec } from './subtitle-codecs';
import { normalizeLangCode } from './language.utils';

/** Minimal subtitle row shape the builder needs (satisfied by SubtitleFileRow). */
export interface SubtitleRowLike {
  id: number;
  mediaFileId: number;
  language: string;
  codec?: string | null;
  forced?: boolean | null;
  hearingImpaired?: boolean | null;
  /** A sidecar file, not a stream of the container. */
  external: boolean;
  /** The sidecar's path, which only the account's rows carry: a format hint for labels. */
  relativePath?: string | null;
  streamIndex?: number | null;
  providerType?: string | null;
  burnIn?: boolean;
}

/** A library row, which says sidecar by carrying a path. */
export function withExternal<R extends { relativePath?: string | null }>(row: R): R & { external: boolean } {
  return { ...row, external: !!row.relativePath };
}

/** Embedded subtitle streams as `streamInfo.subtitles` lists them. */
export type SubtitleStreams =
  | { streamIndex: number; title?: string | null; languageTag?: string | null; trackMarkers?: readonly string[] }[]
  | null
  | undefined;

function embeddedStream(sub: Pick<SubtitleRowLike, 'external' | 'streamIndex'>, streams: SubtitleStreams) {
  if (sub.external || sub.streamIndex == null) return undefined;
  return streams?.find((s) => s.streamIndex === sub.streamIndex);
}

/** The stream title of an embedded row: `subtitle_files` doesn't store it, `streamInfo` does. */
export function embeddedSubtitleTitle(
  sub: Pick<SubtitleRowLike, 'external' | 'streamIndex'>,
  streams: SubtitleStreams,
): string | null {
  return embeddedStream(sub, streams)?.title || null;
}

/** The BCP-47 tag of an embedded row, from `streamInfo` like its title. */
export function embeddedSubtitleTag(
  sub: Pick<SubtitleRowLike, 'external' | 'streamIndex'>,
  streams: SubtitleStreams,
): string | null {
  return embeddedStream(sub, streams)?.languageTag || null;
}

export interface SubtitleTrack {
  /** Stable id: `ext-<id>` for sidecar files, `emb-<streamIndex>` for in-container. */
  key: string;
  subtitleId: number;
  language: string;
  codec: string | null;
  forced: boolean;
  hearingImpaired: boolean;
  relativePath: string | null;
  streamIndex: number | null;
  /** Stream title of an embedded track, when the file carries one. */
  title: string | null;
  /** BCP-47 tag of an embedded track (`es-419`), for the label only. */
  languageTag: string | null;
  /** Server-derived markers of an embedded track (`commentary`, `forced`, …). */
  trackMarkers: readonly string[];
  kind: 'external' | 'embedded';
  /** Origin of the sub — `translated`, `ocr`, `embedded`, or a download
   *  provider name. Surfaced as an origin hint in the track label. */
  providerType: string | null;
  /** Bitmap track (PGS/VOBSUB…) that can't be served as text — burn-in only. */
  isImage: boolean;
  /** ASS/SSA the admin lets burn-in carry: a client that can't draw the styling burns it in. */
  styled: boolean;
}

/** The one rule for burn-in by track type: an image unless the engine draws it from this playback,
 *  styled ASS/SSA unless the engine draws it. */
export function burnsInTrack(
  t: { isImage?: boolean; styled?: boolean },
  draws: { image: boolean; styled: boolean },
): boolean {
  return t.isImage ? !draws.image : !!t.styled && !draws.styled;
}

/** After the server dropped a burn-in: whether the fresh row still claims one (or is gone), so the pick must go. */
export function dropClearsPick(fresh: { isImage?: boolean; styled?: boolean } | undefined): boolean {
  return !fresh || !!fresh.isImage || !!fresh.styled;
}

/** The stable id of a subtitle row, or null when it is neither a sidecar file nor in-container. */
export function subtitleTrackKey(
  sub: Pick<SubtitleRowLike, 'id' | 'external' | 'streamIndex'>,
): { key: string; kind: 'external' | 'embedded' } | null {
  if (sub.external) return { key: `ext-${sub.id}`, kind: 'external' };
  if (sub.streamIndex != null) return { key: `emb-${sub.streamIndex}`, kind: 'embedded' };
  return null;
}

/** Position of a track in the stream manifest: embedded renditions first (by stream
 *  index), then sidecar files (by DB id). Engines list text tracks in this order. */
export function subtitleManifestRank(key: string): number {
  const n = Number(key.slice(4)) || 0;
  return key.startsWith('emb-') ? n : 1_000_000 + n;
}

/** Single source of truth for a file's selectable subtitles, shared by player and cast pickers; languages are canonical ISO 639-1.
 * Dedupes external by id and embedded by stream index; `streams` supplies embedded titles/tags. */
export function buildSubtitleTracks(
  subs: SubtitleRowLike[],
  mediaFileId: number,
  streams?: SubtitleStreams,
): SubtitleTrack[] {
  const out: SubtitleTrack[] = [];
  const seen = new Set<string>();
  for (const sub of subs) {
    if (sub.mediaFileId !== mediaFileId) continue;
    const identity = subtitleTrackKey(sub);
    if (!identity) continue;
    const { key, kind } = identity;
    if (seen.has(key)) continue;
    seen.add(key);

    const markers = embeddedStream(sub, streams)?.trackMarkers ?? [];
    const isImage = isImageBasedSubtitleCodec(sub.codec);
    out.push({
      key,
      subtitleId: sub.id,
      language: normalizeLangCode(sub.language),
      codec: sub.codec ?? null,
      forced: !!sub.forced || markers.includes('forced'),
      hearingImpaired: !!sub.hearingImpaired || markers.includes('hearingImpaired'),
      relativePath: sub.relativePath ?? null,
      streamIndex: sub.streamIndex ?? null,
      title: embeddedSubtitleTitle(sub, streams),
      languageTag: embeddedSubtitleTag(sub, streams),
      trackMarkers: markers,
      kind,
      providerType: sub.providerType ?? null,
      isImage,
      styled: !!sub.burnIn && !isImage,
    });
  }
  return out;
}
