import { Component, ElementRef, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import type { HttpErrorResponse } from '@angular/common/http';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { distinctUntilChanged } from 'rxjs';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { SeasonLabelPipe } from '../../core/pipes/season-label.pipe';
import { LocalizeLanguagePipe } from '../../core/pipes/localize-language.pipe';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { AuthService } from '../../core/services/auth.service';
import { TvService } from '../../core/services/tv.service';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import type { ShareEdition, ShareEpisode, ShareFile, ShareInfo, ShareTitle, ShareTrack } from '../../core/services/playback/share.models';
import { formatTime } from '../../core/utils/player.utils';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';

type State = 'loading' | 'password' | 'closed' | 'ended' | 'failed' | 'ready';

/** What a share holds: one title as its page, several as a grid; the password form before it. */
@Component({
  selector: 'app-share-page',
  imports: [FormsModule, RouterLink, TranslatePipe, ResolveUrlPipe, SeasonLabelPipe, LocalizeLanguagePipe, TvRowDirective],
  templateUrl: './share-page.html',
})
export class SharePageComponent {
  private readonly source = inject(ShareSource);
  private readonly access = inject(PlaybackAccess);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly audio = inject(AudioPlayerService);
  protected readonly signedIn = computed(() => !!this.auth.user());
  private readonly auth = inject(AuthService);
  protected readonly isTv = inject(TvService).isTv;
  private readonly passwordInput = viewChild<ElementRef<HTMLInputElement>>('passwordInput');
  protected readonly busy = signal(false);

  protected readonly state = signal<State>('loading');
  protected readonly wrong = signal<'share_password_wrong' | 'too_many' | null>(null);
  protected password = '';
  /** What the share is opened with: its link, or `member:<id>`. */
  private via = '';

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
    // Another link pasted over this one changes only the fragment.
    this.route.fragment.pipe(distinctUntilChanged(), takeUntilDestroyed()).subscribe(() => void this.start());
    this.route.queryParamMap.pipe(takeUntilDestroyed()).subscribe(() => {
      if (this.state() !== 'ready') return;
      // A dropped session is the effect's below.
      this.show(this.chosen()).catch((err) => this.source.lost() || this.fail(err as HttpErrorResponse, true));
    });
    effect(() => {
      if (this.source.lost() && untracked(this.state) === 'ready') untracked(() => void this.start());
    });
    // `autofocus` only works for the first insertion.
    effect(() => this.passwordInput()?.nativeElement.focus());
  }

  private async start(again = false): Promise<void> {
    this.state.set('loading');
    const shareId = this.route.snapshot.paramMap.get('shareId');
    const fragment = this.route.snapshot.fragment ?? '';
    this.via = shareId ? `member:${shareId}` : fragment || (this.source.via ?? '');
    if (!this.via) return this.state.set('closed');
    // A link's own address wins over what the tab holds.
    const held = shareId || fragment ? this.source.holds(this.via) : this.source.holds();
    const known = this.source.via === this.via;
    try {
      if (!held) await this.source.openVia(this.via);
      if (shareId) return void (await this.router.navigate(['/share'], { replaceUrl: true }));
      await this.load();
    } catch (err) {
      // The token was refused under this page: open it once more.
      if (this.source.lost() && !again) return this.start(true);
      this.fail(err as HttpErrorResponse, known);
    }
  }

  private async load(): Promise<void> {
    const { share, titles } = await this.source.content();
    this.info.set(share);
    this.titles.set(titles);
    await this.show(this.chosen());
  }

  private chosen(): number {
    const titles = this.titles();
    return Number(this.route.snapshot.queryParamMap.get('mediaId')) || (titles.length === 1 ? titles[0].id : 0);
  }

  private async show(mediaId: number): Promise<void> {
    if (!this.titles().some((t) => t.id === mediaId)) {
      this.title.set(null);
      this.state.set('ready');
      return;
    }
    this.title.set(await this.source.media(mediaId));
    this.state.set('ready');
  }

  /** `known`: the share had opened before, or is a member's, so it has ended rather than never existed. */
  private fail(err: HttpErrorResponse, known: boolean, passwordSent = false): void {
    const message = (err.error as { message?: string } | null)?.message;
    if (err.status === 404) this.state.set(known || this.via.startsWith('member:') ? 'ended' : 'closed');
    else if (err.status === 401 && message?.startsWith('share_password')) {
      this.wrong.set(message === 'share_password_wrong' ? message : null);
      this.state.set('password');
    } else if (err.status === 429 && passwordSent) {
      this.wrong.set('too_many');
      this.state.set('password');
    } else this.state.set('failed');
  }

  protected async submitPassword(): Promise<void> {
    // The form stays, so the field keeps the focus.
    this.busy.set(true);
    try {
      await this.source.openVia(this.via, this.password);
      await this.load();
    } catch (err) {
      this.fail(err as HttpErrorResponse, false, true);
    } finally {
      this.busy.set(false);
    }
  }

  protected retry(): void {
    void this.start();
  }

  protected select(mediaId: number | null): void {
    void this.router.navigate([], { relativeTo: this.route, queryParams: { mediaId }, preserveFragment: true });
  }

  protected selectSeason(id: number): void {
    this.seasonId.set(id);
  }

  // ── Playing ──

  protected resumeAt(mediaId: number, id?: number): number {
    return this.source.startAt(mediaId, id);
  }

  protected fileOf(episode: ShareEpisode): ShareFile | undefined {
    return this.title()?.files?.find((f) => f.episodeId === episode.id);
  }

  protected watch(file: ShareFile, fromStart = false): void {
    const mediaId = this.title()!.id;
    // Without `t` the player asks the share, so a reload resumes where it stopped.
    void this.router.navigate(['/share/watch', file.id], {
      queryParams: { mediaId, ...(file.episodeId ? { episodeId: file.episodeId } : {}), ...(fromStart ? { t: 0 } : {}) },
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
    void this.audio.play({ mediaId: book.id, itemId: edition.itemId, title: book.title, artist: book.authors?.join(', '), coverUrl: edition.coverUrl ?? book.posterUrl });
  }

  protected read(itemId: number): void {
    void this.router.navigate(['/share/read', itemId], { queryParams: { mediaId: this.title()!.id } });
  }
}
