import type { Media } from '../../../core/services/api/media.service';
import type { EditorTarget } from '../../../core/services/metadata-editor.service';
import type { FieldSources, ImageLevel, ImageSlot } from '../../../core/services/api/metadata-edit.models';
import { kindOf } from '../../../core/media-kinds';
import { asBookMedia } from '../../../core/services/api/book-media';
import {
  editionSection,
  episodeSection,
  issueSection,
  mediaSection,
  personSection,
  seasonSection,
  trackSection,
  type SectionSpec,
} from './metadata-edit-section';

export type SlotShape = 'poster' | 'square' | 'wide' | 'logo';

export interface SlotSpec {
  slot: ImageSlot;
  level: ImageLevel;
  id: number;
  shape: SlotShape;
  /** The name `PATCH .../metadata` unlocks the image by. */
  lockField: string;
  /** A video file whose frames the capture panel scrubs; null where a frame is no image of the slot. */
  captureFileId: number | null;
}

export interface SectionInput {
  spec: SectionSpec;
  entity: Record<string, unknown>;
  sources?: FieldSources;
}

export interface EditorModel {
  /** Translation key suffix of what is edited: `movie`, `season`, `track`... */
  kind: string;
  title: string;
  detail: string | null;
  imageUrl: string | null;
  sections: SectionInput[];
  slots: SlotSpec[];
  /** Translation key of the note an image-less target shows. */
  noImages: string | null;
  /** The title the Distribution and Identifiers tabs act on. */
  media: Media | null;
}

const asRecord = (v: unknown): Record<string, unknown> => v as Record<string, unknown>;

function fileOf(media: Media, episodeId: number | null): number | null {
  return media.files?.find((f) => (f.episodeId ?? null) === episodeId)?.id ?? null;
}

/** The array form of the book payload as the object form of the edit routes. */
function sourceMap(list: { field: string; provider: string | null; locked: boolean }[]): FieldSources {
  return Object.fromEntries(list.map((s) => [s.field, { provider: s.provider, locked: s.locked }]));
}

export function modelOf(target: EditorTarget): EditorModel {
  switch (target.kind) {
    case 'media': {
      const m = target.media;
      const book = asBookMedia(m)?.book;
      const families = kindOf(m.type).families;
      const audio = families.every((f) => f === 'audio') || (!!book?.editions.length && book.editions.every((e) => e.family === 'audio'));
      const video = families.includes('video');
      const series = kindOf(m.type).hasSeasons;
      const slots: SlotSpec[] = [
        { slot: 'poster', level: 'media', id: m.id, shape: audio ? 'square' : 'poster', lockField: 'posterUrl', captureFileId: null },
        ...(video
          ? [
              { slot: 'fanart', level: 'media', id: m.id, shape: 'wide', lockField: 'fanartUrl', captureFileId: series ? null : fileOf(m, null) } as SlotSpec,
              { slot: 'logo', level: 'media', id: m.id, shape: 'logo', lockField: 'logoUrl', captureFileId: null } as SlotSpec,
            ]
          : []),
      ];
      return {
        kind: m.type,
        title: m.title,
        detail: m.year ? String(m.year) : null,
        imageUrl: m.posterUrl,
        sections: [
          { spec: mediaSection(m), entity: asRecord(m), sources: m.fieldSources },
          ...(book?.editions ?? []).map((e) => ({ spec: editionSection(e), entity: asRecord(e), sources: sourceMap(e.fieldSources) })),
        ],
        slots,
        noImages: null,
        media: m,
      };
    }
    case 'season':
      return {
        kind: 'season',
        title: target.media.title,
        detail: String(target.season.seasonNumber),
        imageUrl: target.season.posterUrl,
        sections: [{ spec: seasonSection(target.season), entity: asRecord(target.season), sources: target.season.fieldSources }],
        slots: [{ slot: 'poster', level: 'item-groups', id: target.season.id, shape: 'poster', lockField: 'posterUrl', captureFileId: null }],
        noImages: null,
        media: null,
      };
    case 'episode':
      return {
        kind: 'episode',
        title: target.episode.title ?? target.media.title,
        detail: `S${target.season.seasonNumber}E${target.episode.episodeNumber}`,
        imageUrl: target.episode.stillUrl ?? null,
        sections: [{ spec: episodeSection(target.episode), entity: asRecord(target.episode), sources: target.episode.fieldSources }],
        slots: [{ slot: 'still', level: 'items', id: target.episode.id, shape: 'wide', lockField: 'stillUrl', captureFileId: fileOf(target.media, target.episode.id) }],
        noImages: null,
        media: null,
      };
    case 'track':
      return {
        kind: 'track',
        title: target.track.title,
        detail: target.media.title,
        imageUrl: target.media.posterUrl,
        sections: [{ spec: trackSection(target.track), entity: asRecord(target.track), sources: target.track.fieldSources }],
        slots: [],
        noImages: 'metadata_editor.no_images_track',
        media: null,
      };
    case 'issue':
      return {
        kind: 'issue',
        title: target.issue.title || target.media.title,
        detail: target.issue.number,
        imageUrl: null,
        sections: [{ spec: issueSection(target.issue), entity: asRecord(target.issue), sources: target.issue.fieldSources }],
        slots: [],
        noImages: 'metadata_editor.no_images_issue',
        media: null,
      };
    case 'person':
      return {
        kind: 'person',
        title: target.person.name,
        detail: null,
        imageUrl: target.person.avatarUrl,
        sections: [{ spec: personSection(target.person), entity: asRecord(target.person), sources: target.person.fieldSources }],
        slots: [{ slot: 'photo', level: 'persons', id: target.person.id, shape: 'square', lockField: 'avatarUrl', captureFileId: null }],
        noImages: null,
        media: null,
      };
  }
}
