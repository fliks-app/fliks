import { Component, DestroyRef, computed, inject, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import type { HttpErrorResponse } from '@angular/common/http';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { SeasonLabelPipe } from '../../core/pipes/season-label.pipe';
import { LocalizeLanguagePipe } from '../../core/pipes/localize-language.pipe';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import type { ShareEdition, ShareEpisode, ShareFile, ShareInfo, ShareTitle, ShareTrack } from '../../core/services/playback/share.models';
import { formatTime } from '../../core/utils/player.utils';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';

type State = 'loading' | 'password' | 'closed' | 'failed' | 'ready';

/** What a share holds: one title as its page, several as a grid; the password form before it. */
@Component({
  selector: 'app-share-page',
  imports: [FormsModule, TranslatePipe, ResolveUrlPipe, SeasonLabelPipe, LocalizeLanguagePipe, TvRowDirective],
  templateUrl: './share-page.html',
})
export class SharePageComponent {
  private readonly source = inject(ShareSource);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly audio = inject(AudioPlayerService);
  private readonly access = inject(PlaybackAccess);
  private readonly destroyRef = inject(DestroyRef);

  protected readonly state = signal<State>('loading');
  protected readonly wrong = signal<'share_password_wrong' | 'too_many' | null>(null);
  protected password = '';
  private link = '';

  protected readonly info = signal<ShareInfo | null>(null);
  protected readonly titles = signal<ShareTitle[]>([]);
  /** The one title shown as its page; null shows the grid. */
  protected readonly title = signal<ShareTitle | null>(null);
  private readonly seasonId = signal<number | null>(null);
  protected readonly season = computed(() => {
    const seasons = this.title()?.seasons ?? [];
    return seasons.find((s) => s.id === this.seasonId()) ?? seasons[0] ?? null;
  });

  protected readonly formatTime = formatTime;

  constructor() {
    void this.start();
  }

  private async start(): Promise<void> {
    const shareId = Number(this.route.snapshot.paramMap.get('shareId'));
    try {
      if (shareId) {
        if (!this.source.holds(`member:${shareId}`)) await this.source.openAsMember(shareId);
        await this.router.navigate(['/share'], { replaceUrl: true });
        return;
      }
      this.link = this.route.snapshot.fragment ?? '';
      if (this.link ? !this.source.holds(this.link) : !this.source.holds()) {
        if (!this.link) return this.state.set('closed');
        await this.source.openLink(this.link);
      }
      await this.load();
    } catch (err) {
      this.fail(err as HttpErrorResponse);
    }
  }

  private async load(): Promise<void> {
    const { share, titles } = await this.source.content();
    this.info.set(share);
    this.titles.set(titles);
    this.route.queryParamMap.pipe(takeUntilDestroyed(this.destroyRef)).subscribe((q) => {
      const id = Number(q.get('mediaId')) || (titles.length === 1 ? titles[0].id : 0);
      void this.show(id);
    });
  }

  private async show(mediaId: number): Promise<void> {
    if (!this.titles().some((t) => t.id === mediaId)) {
      this.title.set(null);
      this.state.set('ready');
      return;
    }
    try {
      this.title.set(await this.source.media(mediaId));
      this.state.set('ready');
    } catch (err) {
      this.fail(err as HttpErrorResponse);
    }
  }

  private fail(err: HttpErrorResponse): void {
    const message = (err.error as { message?: string } | null)?.message;
    if (err.status === 404) this.state.set('closed');
    else if (err.status === 401 && message?.startsWith('share_password')) {
      this.wrong.set(message === 'share_password_wrong' ? message : null);
      this.state.set('password');
    } else if (err.status === 429) {
      this.wrong.set('too_many');
      this.state.set('password');
    } else this.state.set('failed');
  }

  protected async submitPassword(): Promise<void> {
    this.state.set('loading');
    try {
      await this.source.openLink(this.link, this.password);
      await this.load();
    } catch (err) {
      this.fail(err as HttpErrorResponse);
    }
  }

  protected retry(): void {
    this.state.set('loading');
    void this.start();
  }

  protected select(mediaId: number | null): void {
    void this.router.navigate([], { relativeTo: this.route, queryParams: { mediaId } });
  }

  protected selectSeason(id: number): void {
    this.seasonId.set(id);
  }

  // ── Playing ──

  protected resumeAt(mediaId: number, id?: number): number {
    return this.source.resumeAt(mediaId, id);
  }

  protected fileOf(episode: ShareEpisode): ShareFile | undefined {
    return this.title()?.files?.find((f) => f.episodeId === episode.id);
  }

  protected watch(file: ShareFile, fromStart = false): void {
    const mediaId = this.title()!.id;
    const t = fromStart ? 0 : this.resumeAt(mediaId, file.episodeId ?? undefined);
    void this.router.navigate(['/share/watch', file.id], {
      queryParams: { mediaId, ...(file.episodeId ? { episodeId: file.episodeId } : {}), ...(t ? { t } : {}) },
    });
  }

  protected async playTracks(from: ShareTrack | null): Promise<void> {
    const album = this.title()!;
    if (!(await this.access.use(this.source))) return;
    const tracks = album.tracks ?? [];
    void this.audio.playTracks(
      tracks.map((t) => ({
        itemId: t.itemId,
        mediaId: album.id,
        title: t.title,
        artists: t.artist,
        albumTitle: album.title,
        coverUrl: t.coverUrl,
        durationSeconds: t.durationSeconds,
        gain: null,
        peak: null,
        albumGain: null,
        albumPeak: null,
      })),
      from ? tracks.indexOf(from) : 0,
    );
  }

  protected async listen(edition: ShareEdition): Promise<void> {
    const book = this.title()!;
    if (!(await this.access.use(this.source))) return;
    void this.audio.play(
      { mediaId: book.id, itemId: edition.itemId, title: book.title, artist: book.authors?.join(', '), coverUrl: edition.coverUrl ?? book.posterUrl },
      { startAt: this.resumeAt(book.id, edition.itemId) },
    );
  }

  protected read(itemId: number): void {
    void this.router.navigate(['/share/read', itemId], { queryParams: { mediaId: this.title()!.id } });
  }
}
