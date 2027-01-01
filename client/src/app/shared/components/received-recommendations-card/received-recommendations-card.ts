import {
  Component,
  OnInit,
  computed,
  inject,
  signal,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import {
  ReceivedRecommendation,
  SocialApiService,
} from '../../../core/services/api/social-api.service';
import { keepRouteFresh } from '../../../core/services/keep-route-fresh';
import { SseService } from '../../../core/services/sse.service';
import { TvService } from '../../../core/services/tv.service';
import { DropdownMenuComponent } from '../dropdown-menu';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { AddToPlaylistService } from '../../../core/services/add-to-playlist.service';
import { LikesApiService } from '../../../core/services/api/likes-api.service';
import { CachedSrcDirective } from '../../directives/cached-src.directive';
import { itemArtwork } from '../../utils/media-artwork.util';
import { KIND_REGISTRY, mediaDetailLink } from '../../../core/media-kinds';
import { ReceivedShare, SharesApiService } from '../../../core/services/api/shares-api.service';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';

/** A recommendation, or a share (`shareId`), as the row shows it. */
type ReceivedItem = ReceivedRecommendation & { shareId?: number; link: string[]; menu: boolean };

/** Home widget of content other members shared or recommended (linked, dismissible), live via the `social.content_recommended` and `social.share_received` SSE;
 *  renders nothing when empty or on TV, where the social surface is hidden. */
@Component({
  selector: 'app-received-recommendations-card',
  imports: [
    CachedSrcDirective,
    RouterLink,
    TranslatePipe,
    DropdownMenuComponent,
    TvRowDirective,
    ResolveUrlPipe, LucideDynamicIcon],
  templateUrl: './received-recommendations-card.html',
  host: { class: 'contents' },
})
export class ReceivedRecommendationsCardComponent implements OnInit {
  protected readonly icons = icons;

  private readonly api = inject(SocialApiService);
  private readonly shares = inject(SharesApiService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly translate = inject(TranslateService);
  private readonly sse = inject(SseService);
  private readonly addToPlaylistService = inject(AddToPlaylistService);
  private readonly likesApi = inject(LikesApiService);
  readonly tv = inject(TvService);
  protected readonly itemArtwork = itemArtwork;

  readonly items = signal<ReceivedItem[]>([]);
  readonly busyId = signal<number | null>(null);

  /** Recommendations grouped by sender, each group keeping the newest-first feed order. */
  readonly grouped = computed(() => {
    const groups: {
      senderId: number;
      senderName: string;
      items: ReceivedItem[];
    }[] = [];
    const byId = new Map<number, (typeof groups)[number]>();
    for (const item of this.items()) {
      let group = byId.get(item.sender.id);
      if (!group) {
        group = { senderId: item.sender.id, senderName: item.sender.username, items: [] };
        byId.set(item.sender.id, group);
        groups.push(group);
      }
      group.items.push(item);
    }
    return groups;
  });

  constructor() {
    // Home is a cached route, so ngOnInit doesn't run again on return.
    keepRouteFresh({ refresh: () => { if (!this.tv.isTv()) void this.load(); } });
    // Refresh the moment a new recommendation SSE arrives, without waiting for
    // the next page load.
    this.sse.on('social.content_recommended').pipe(takeUntilDestroyed()).subscribe(() => void this.load());
    this.sse.on('social.share_received').pipe(takeUntilDestroyed()).subscribe(() => void this.load());
  }

  ngOnInit(): void {
    if (!this.tv.isTv()) void this.load();
  }

  private async load(): Promise<void> {
    const shares = this.serverVersion.supports(SERVER_SINCE.shares)
      ? this.shares.received({ force: true }).catch(() => [])
      : Promise.resolve([]);
    try {
      const recommended = await this.api.receivedRecommendations({ force: true });
      const items = [
        ...recommended.map((r) => ({ ...r, link: mediaDetailLink(r.mediaType, r.mediaId, r.episodeId), menu: true })),
        ...(await shares).filter((s) => s.targets.length).map((s) => this.shareItem(s)),
      ];
      this.items.set(items.sort((a, b) => b.createdAt.localeCompare(a.createdAt)));
    } catch {
      /* interceptor surfaces errors */
    }
  }

  /** A title the member already sees opens its own page; anything else opens the share. */
  private shareItem(share: ReceivedShare): ReceivedItem {
    const [first] = share.targets;
    const single = share.targets.length === 1;
    const own = single && first.inLibrary;
    // Elsewhere `itemId` is a track, edition or issue, which likes cannot name.
    const episodeId = KIND_REGISTRY[first.type].hasSeasons ? (first.itemId ?? null) : null;
    return {
      // Negative: a share id and a recommendation id share the list.
      id: -share.id,
      shareId: share.id,
      sender: share.from,
      message: share.message,
      createdAt: share.createdAt,
      mediaId: first.mediaId,
      mediaType: first.type,
      title: single ? first.title : share.name,
      label: single ? first.subtitle : this.translate.instant('share.titles', { n: share.targets.length }),
      posterUrl: first.posterUrl,
      fanartUrl: null,
      stillUrl: null,
      seasonId: first.groupId ?? null,
      episodeId,
      liked: first.liked,
      menu: own && (episodeId != null || first.itemId == null),
      link: own ? mediaDetailLink(first.type, first.mediaId, episodeId) : ['/share/with-me', String(share.id)],
    };
  }

  async dismiss(item: ReceivedItem): Promise<void> {
    if (this.busyId()) return;
    this.busyId.set(item.id);
    try {
      await (item.shareId ? this.shares.dismiss(item.shareId) : this.api.dismissRecommendation(item.id));
      this.items.update((list) => list.filter((r) => r.id !== item.id));
    } finally {
      this.busyId.set(null);
    }
  }

  async toggleLike(item: ReceivedItem): Promise<void> {
    const target = {
      mediaId: item.mediaId,
      seasonId: item.seasonId ?? undefined,
      episodeId: item.episodeId ?? undefined,
    };
    const nowLiked = !item.liked;
    try {
      await (nowLiked ? this.likesApi.like(target) : this.likesApi.unlike(target));
      this.items.update((list) =>
        list.map((r) => (r.id === item.id ? { ...r, liked: nowLiked } : r)),
      );
    } catch {
      /* interceptor surfaces errors */
    }
  }

  addToPlaylist(item: ReceivedRecommendation): void {
    this.addToPlaylistService.open(
      item.episodeId != null
        ? { episodeId: item.episodeId }
        : item.seasonId != null
          ? { seasonId: item.seasonId }
          : { mediaId: item.mediaId },
    );
  }
}
