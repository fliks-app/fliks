import { NgTemplateOutlet } from '@angular/common';
import { NO_ERRORS_SCHEMA, Pipe, PipeTransform, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, convertToParamMap } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { PartyApiService } from '../../../core/services/api/party-api.service';
import { PlaylistsApiService } from '../../../core/services/api/playlists-api.service';
import { SocialApiService } from '../../../core/services/api/social-api.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { AuthService } from '../../../core/services/auth.service';
import { AutoDownloadService } from '../../../core/services/auto-download.service';
import { CardActionsService } from '../../../core/services/card-actions.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { MediaStartService } from '../../../core/services/media-start.service';
import { MusicDownloadsService } from '../../../core/services/music-downloads.service';
import { PartyService } from '../../../core/services/party/party.service';
import { ToastService } from '../../../core/services/toast.service';
import { TvService } from '../../../core/services/tv.service';
import { PlaylistDetailComponent } from './playlist-detail';

@Pipe({ name: 'translate' })
class Translate implements PipeTransform { transform = (v: string) => v; }
@Pipe({ name: 'translatePlural' })
class TranslatePlural implements PipeTransform { transform = (v: string) => v; }
@Pipe({ name: 'resolveUrl' })
class ResolveUrl implements PipeTransform { transform = (v: string | null) => v; }

describe('PlaylistDetailComponent', () => {
  it('opens a series group from a focusable button', async () => {
    const episode = { itemId: 1, media: { id: 3, title: 'Show' }, episode: { episodeNumber: 1 }, progressPercent: 0 };
    const api = { get: vi.fn(async () => ({ id: 7, name: 'List', role: 'owner', posters: [] })), items: vi.fn(async () => [episode]), m3uSupported: () => true };
    TestBed.configureTestingModule({
      providers: [
        { provide: ActivatedRoute, useValue: { paramMap: of(convertToParamMap({ id: '7' })) } },
        { provide: Router, useValue: {} },
        { provide: PlaylistsApiService, useValue: api },
        { provide: AuthService, useValue: { user: signal({ id: 1 }), sharingDisabled: signal(false) } },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
        { provide: TvService, useValue: { isTv: () => true } },
        { provide: PartyApiService, useValue: { canCreate: () => false } },
        { provide: MusicDownloadsService, useValue: { itemIds: signal(new Set()) } },
        ...[ToastService, ConfirmationService, StreamingApiService, AutoDownloadService, SocialApiService, PartyService,
          AudioPlayerService, CardActionsService, MediaStartService].map((provide) => ({ provide, useValue: {} })),
      ],
    }).overrideComponent(PlaylistDetailComponent, { set: { imports: [NgTemplateOutlet, Translate, TranslatePlural, ResolveUrl], schemas: [NO_ERRORS_SCHEMA] } });
    const fixture = TestBed.createComponent(PlaylistDetailComponent);
    const el: HTMLElement = fixture.nativeElement;
    const row = await vi.waitFor(() => {
      fixture.detectChanges();
      const button = el.querySelector<HTMLButtonElement>('button[aria-expanded]');
      expect(button).not.toBeNull();
      return button!;
    });
    row.click();
    fixture.detectChanges();
    expect(row.getAttribute('aria-expanded')).toBe('true');
  });

  it('leaves for the playlists when asked for the queue, which has no page', async () => {
    const router = { navigate: vi.fn() };
    const api = { get: vi.fn(async () => ({ id: 7, name: 'Queue', queue: 'video', role: 'owner', posters: [] })), items: vi.fn(async () => []), m3uSupported: () => true };
    TestBed.configureTestingModule({
      providers: [
        { provide: ActivatedRoute, useValue: { paramMap: of(convertToParamMap({ id: '7' })) } },
        { provide: Router, useValue: router },
        { provide: PlaylistsApiService, useValue: api },
        { provide: AuthService, useValue: { user: signal({ id: 1 }), sharingDisabled: signal(false) } },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
        ...[ToastService, ConfirmationService, TvService, StreamingApiService, AutoDownloadService, SocialApiService, PartyService,
          AudioPlayerService, MusicDownloadsService, PartyApiService, CardActionsService, MediaStartService].map((provide) => ({ provide, useValue: {} })),
      ],
    }).overrideComponent(PlaylistDetailComponent, { set: { template: '', imports: [] } });
    const fixture = TestBed.createComponent(PlaylistDetailComponent);
    fixture.detectChanges();
    await vi.waitFor(() => expect(router.navigate).toHaveBeenCalledWith(['/playlists'], { replaceUrl: true }));
    expect(fixture.componentInstance.playlist()).toBeNull();
  });
});
