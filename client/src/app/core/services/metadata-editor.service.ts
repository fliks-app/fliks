import { Injectable, Injector, computed, inject, signal } from '@angular/core';
import { AuthService } from './auth.service';
import { ServerVersionService } from './server-version.service';
import { MetadataEditApiService } from './api/metadata-edit-api.service';
import type { FieldSources } from './api/metadata-edit.models';
import { TvService } from './tv.service';
import type { Media, Season, Episode } from './api/media.service';
import type { Track } from './api/music.models';
import type { ComicIssue } from './api/comics.models';

/** What the editor opens on: a title, or one of its parts. */
export type EditorTarget =
  | { kind: 'media'; media: Media }
  | { kind: 'season'; media: Media; season: Season }
  | { kind: 'episode'; media: Media; season: Season; episode: Episode }
  | { kind: 'track'; media: Media; track: Track }
  | { kind: 'issue'; media: Media; issue: ComicIssue }
  | { kind: 'person'; person: { id: number; name: string; avatarUrl: string | null; biography: string | null; sortName?: string | null; fieldSources?: FieldSources } };

/** App-wide broker for the metadata editor, shaped like {@link IdentifyModalService}: one layout dialog opened from any page. */
@Injectable({ providedIn: 'root' })
export class MetadataEditorService {
  private readonly auth = inject(AuthService);
  private readonly tv = inject(TvService);
  private readonly injector = inject(Injector);
  private counter = 0;
  readonly request = signal<{ target: EditorTarget; n: number } | null>(null);
  /** Raised when the dialog closes after a change, so the opener reloads. */
  readonly saved = signal(0);

  /** Editing is for `media.edit`, never on a TV, and only where the server has the routes. */
  readonly canEdit = computed(() => !this.tv.isTv() && this.auth.hasPermission('media.edit') && this.injector.get(ServerVersionService).supports(MetadataEditApiService.since));

  open(target: EditorTarget): void {
    this.request.set({ target, n: ++this.counter });
  }

  clear(): void {
    this.request.set(null);
  }

  markSaved(): void {
    this.saved.update((n) => n + 1);
  }
}
