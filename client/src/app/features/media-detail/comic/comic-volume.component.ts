import { DatePipe, NgTemplateOutlet } from '@angular/common';
import { Component, computed, inject, input, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import type { MediaActionHandlers } from '../../../core/plugin-ui/media-action-registry';
import type { Media } from '../../../core/services/api/media.service';
import type { ComicDetail, ComicIssue } from '../../../core/services/api/comics.models';
import { AuthService } from '../../../core/services/auth.service';
import { ShareService, itemShare } from '../../../core/services/share.service';
import { MetadataEditorService } from '../../../core/services/metadata-editor.service';
import { CardActionsService } from '../../../core/services/card-actions.service';
import { MediaActionsController } from '../../../shared/utils/media-actions-controller';
import { openMediaMenu } from '../../../shared/utils/media-menu';
import { DetailHeroComponent } from '../../../shared/components/detail-hero/detail-hero';
import { DetailSectionComponent } from '../../../shared/components/detail-section/detail-section';
import { LikesApiService } from '../../../core/services/api/likes-api.service';
import { LikeController } from '../../../shared/utils/like-controller';
import { ProviderAttributionComponent } from '../../../shared/components/provider-attribution/provider-attribution';
import { readRoute } from '../../../core/services/media-start.service';
import { asComicMedia, nextIssue } from './comic-media';
import { AcquisitionStatusComponent } from '../../../shared/components/acquisition-status/acquisition-status';
import { AcquisitionLineComponent } from '../../../shared/components/acquisition-line/acquisition-line';
import type { AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import type { AcquisitionActionId } from '../../../shared/utils/acquisition-status';
import { heroAcquisitionChip } from '../acquisition-hero';
import { MEDIA_DETAIL_HOST } from '../media-detail-host';
import { heroDesktopLayout } from '../../../shared/components/hero-base/hero-base';
import { pendingRequest } from '../../../core/services/api/requests.service';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { CachedSrcDirective } from '../../../shared/directives/cached-src.directive';

/** The page of a comic volume, rendered by the media detail page for the `comic` kind. */
@Component({
  selector: 'app-comic-volume',
  imports: [
    AcquisitionStatusComponent,
    AcquisitionLineComponent,
    RouterLink,
    DatePipe,
    NgTemplateOutlet,
    TranslatePipe,
    DetailHeroComponent,
    DetailSectionComponent,
    ProviderAttributionComponent,
    LucideDynamicIcon,
    ResolveUrlPipe,
    CachedSrcDirective,
  ],
  templateUrl: './comic-volume.component.html',
  host: { class: 'block' },
})
export class ComicVolumeComponent {
  protected readonly icons = icons;

  /** The card handoff (list shape) until the full volume lands. */
  readonly media = input.required<Media>();
  protected readonly desktop = heroDesktopLayout();
  private readonly host = inject(MEDIA_DETAIL_HOST);

  protected readonly like = new LikeController(
    { media: () => this.media(), episodeMode: () => false, focusedEpisode: () => null },
    inject(LikesApiService),
  );
  private readonly translate = inject(TranslateService);

  private readonly auth = inject(AuthService);
  protected readonly shares = inject(ShareService);
  private readonly editor = inject(MetadataEditorService);
  protected readonly canEdit = this.editor.canEdit;
  protected readonly comic = computed<ComicDetail | null>(() => asComicMedia(this.media())?.comic ?? null);
  protected readonly title = computed(() => this.media().title);
  protected readonly overview = computed(() => this.media().overview);
  private readonly issues = computed(() => this.comic()?.issues ?? []);
  protected readonly main = computed(() => this.issues().filter((i) => !i.annual));
  protected readonly annuals = computed(() => this.issues().filter((i) => i.kind === 'annual'));
  protected readonly specials = computed(() => this.issues().filter((i) => i.kind === 'special'));
  protected readonly next = computed(() => nextIssue(this.issues()));
  protected readonly started = computed(() => !!this.next() && this.next()!.progression != null);
  protected readonly readCount = computed(() => this.issues().filter((i) => i.finished).length);
  protected readonly progressPercent = computed(() => (this.issues().length ? (this.readCount() / this.issues().length) * 100 : 0));
  protected readonly progressLabel = computed(() =>
    this.comic() ? this.translate.instant('comic.read_count', { read: this.readCount(), total: this.issues().length }) : null,
  );
  protected readonly actions = computed<MediaActionHandlers>(() => (this.canEdit() && this.comic() ? { 'media.edit': () => this.editor.open({ kind: 'media', media: this.media() }) } : {}));
  private readonly cardActions = inject(CardActionsService);
  private readonly activeIssue = signal<ComicIssue | null>(null);
  private readonly issueActions = new MediaActionsController({
    base: () => ({ mediaId: this.media().id, kind: 'comic', level: 'item', itemId: this.activeIssue()?.itemId }),
    facts: () => ({
      isAdmin: this.auth.hasPermission('settings.access'),
      hasFiles: this.activeIssue()?.mediaFileId != null,
      identified: true,
    }),
  });
  protected readonly canAcquire = computed(() => this.issueActions.rows().length > 0);
  /** What the volume's acquisition status reads. */
  protected readonly titleFacts = computed<AcquisitionFacts>(() => {
    const m = this.media();
    const state = this.host.requestFlow.titleState();
    return {
      scope: 'title',
      mediaId: m.id,
      mediaType: 'comic',
      hasFile: this.issues().some((i) => i.mediaFileId != null),
      monitored: m.monitored,
      unit: m.acquisition,
      editableProfile: false,
      request: pendingRequest(state),
      canRequest: this.host.requestFlow.canRequest(),
      canApprove: this.host.requestFlow.canApprove(),
      watching: state?.watching ?? false,
    };
  });
  private readonly chip = heroAcquisitionChip(() => this.titleFacts());
  protected readonly headerBadge = this.chip.badge;
  protected readonly openDownloadDetail = this.chip.open;

  /** Where each issue without a file stands. */
  protected readonly issueFacts = computed(() => {
    const m = this.media();
    return new Map(
      this.issues().map((i): [number, AcquisitionFacts] => [
        i.itemId,
        { scope: 'item', mediaId: m.id, mediaType: 'comic', itemId: i.itemId, hasFile: i.mediaFileId != null, monitored: true, unit: i.acquisition, parent: m.acquisition },
      ]),
    );
  });

  protected onAcquisitionAct(id: AcquisitionActionId): void {
    switch (id) {
      case 'monitor':
        void this.host.toggleMonitored();
        break;
      case 'request':
        this.host.requestFlow.openForMedia();
        break;
      case 'notify':
        void this.host.requestFlow.notifyMe();
        break;
      case 'approve':
        void this.host.requestFlow.approve();
        break;
    }
  }

  protected readonly readLink = (itemId: number) => readRoute(this.media().id, itemId);
  protected percent(p: number | null): number {
    return Math.round((p ?? 0) * 100);
  }

  protected openIssueMenu(i: ComicIssue, anchor: HTMLElement): void {
    this.activeIssue.set(i);
    const title = this.translate.instant('comic.' + i.kind + '_number', { n: i.number });
    const share = this.canShare(i)
      ? [{ labelKey: 'share.menu_item', icon: 'share-2', run: () => this.shares.open(this.issueShare(i)) }]
      : [];
    openMediaMenu(this.cardActions, this.canAcquire() ? this.issueActions.rows() : [], anchor, { title, imageUrl: null }, undefined, share);
  }

  protected canShare(i: ComicIssue): boolean {
    return i.mediaFileId != null && this.shares.offers(this.issueShare(i));
  }

  private issueShare(i: ComicIssue) {
    const mediaId = this.media().id;
    const choices = this.issues()
      .filter((x) => x.mediaFileId != null)
      .map((x) => ({ target: { mediaId, itemId: x.itemId }, label: `#${x.number} ${x.title ?? ''}`.trim() }));
    return itemShare(mediaId, this.media().title, i.itemId, choices);
  }

  protected openIssue(i: ComicIssue): void {
    this.editor.open({ kind: 'issue', media: this.media(), issue: i });
  }
}
