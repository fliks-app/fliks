import { Injectable, inject, signal } from '@angular/core';
import type { MediaType } from '../enums/media-type.enum';
import type { Share, ShareTarget } from './api/shares-api.service';
import { AuthService } from './auth.service';
import { SERVER_SINCE, ServerVersionService } from './server-version.service';
import { TvService } from './tv.service';

export interface ShareChoice {
  target: ShareTarget;
  label: string;
}

export interface ShareRequest {
  /** What is being shared, as the dialog names it. */
  name: string;
  targets: ShareTarget[];
  /** The plain recommendation naming the same thing, where there is one. */
  recommend?: { mediaId: number; seasonId?: number; episodeId?: number };
  type?: MediaType;
  /** A film or episode without a file: only the plain recommendation can name it. */
  nothingToPlay?: boolean;
  /** Siblings the user may add: other episodes, tracks or issues. */
  choices?: ShareChoice[];
  /** Edits this share instead of creating one. */
  share?: Share;
}

/** What the dialog offers: a share or a plain recommendation to members, and a public link. */
export interface ShareTabs {
  member: 'share' | 'recommend' | null;
  link: boolean;
}

/** A movie, series, book or album; one of its seasons; or one of its episodes. */
export function titleShare(
  mediaId: number,
  name: string,
  { seasonId, episodeId, type, nothingToPlay }: { seasonId?: number; episodeId?: number; type?: MediaType; nothingToPlay?: boolean } = {},
): ShareRequest {
  const part = episodeId ? { itemId: episodeId } : seasonId ? { groupId: seasonId } : {};
  return { name, type, nothingToPlay, targets: [{ mediaId, ...part }], recommend: { mediaId, seasonId, episodeId } };
}

/** Tracks, editions and issues: no recommendation names them. */
export function itemShare(mediaId: number, name: string, itemId: number, choices?: ShareChoice[]): ShareRequest {
  return { name, targets: [{ mediaId, itemId }], choices };
}

/** App-wide broker of the share dialog; `n` is monotonic so asking again for the same thing still opens it. */
@Injectable({ providedIn: 'root' })
export class ShareService {
  private readonly auth = inject(AuthService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly tv = inject(TvService);
  private counter = 0;

  readonly request = signal<{ share: ShareRequest; n: number } | null>(null);
  /** Bumped when the dialog created or changed a share, for the lists to reload. */
  readonly changed = signal(0);

  /** The one place deciding who sees the entry and which tabs. */
  tabs(r: Pick<ShareRequest, 'type' | 'recommend' | 'nothingToPlay'>): ShareTabs {
    const social = !this.auth.sharingDisabled();
    const shareable = r.type !== 'podcast' && !r.nothingToPlay && this.serverVersion.supports(SERVER_SINCE.shares);
    const user = this.auth.user();
    return {
      member: social && shareable && user?.canShareMembers ? 'share' : social && r.recommend ? 'recommend' : null,
      link: shareable && !!user?.canSharePublic,
    };
  }

  offers(r: Pick<ShareRequest, 'type' | 'recommend' | 'nothingToPlay'>): boolean {
    // No entry on a TV: too much to type. A share is still edited from its list.
    if (this.tv.isTv()) return false;
    const t = this.tabs(r);
    return t.link || t.member !== null;
  }

  open(share: ShareRequest): void {
    this.request.set({ share, n: ++this.counter });
  }

  /** Consumes the request, so a re-created dialog does not reopen it. */
  clear(): void {
    this.request.set(null);
  }
}
