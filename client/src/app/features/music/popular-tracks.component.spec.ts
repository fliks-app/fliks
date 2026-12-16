import { NO_ERRORS_SCHEMA } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { MusicApiService } from '../../core/services/api/music-api.service';
import type { PopularTrack } from '../../core/services/api/music.models';
import { RequestsService } from '../../core/services/api/requests.service';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { ToastService } from '../../core/services/toast.service';
import { AddDialogComponent } from '../../shared/components/add-dialog/add-dialog';
import { PopularTracksComponent } from './popular-tracks.component';

const row = (over: Partial<PopularTrack>): PopularTrack => ({
  recordingId: null, title: 'Hit', durationMs: null, listenCount: null, albumExternalId: null, albumTitle: null, coverUrl: null, track: null, ...over,
});

describe('PopularTracksComponent', () => {
  const resolve = vi.fn();
  const error = vi.fn();

  beforeEach(() => {
    resolve.mockReset();
    error.mockReset();
  });

  function setup(tracks: PopularTrack[]) {
    TestBed.configureTestingModule({
      providers: [
        provideTranslateService(),
        { provide: MusicApiService, useValue: { resolve } },
        { provide: ToastService, useValue: { error } },
        { provide: AudioPlayerService, useValue: {} },
        { provide: RequestsService, useValue: { canAdd: () => true, autoKinds: () => new Set() } },
      ],
    }).overrideComponent(PopularTracksComponent, { remove: { imports: [AddDialogComponent] }, add: { schemas: [NO_ERRORS_SCHEMA] } });
    const f = TestBed.createComponent(PopularTracksComponent);
    f.componentRef.setInput('tracks', tracks);
    f.componentRef.setInput('artist', 'Band');
    f.componentRef.setInput('wantable', true);
    f.detectChanges();
    return f;
  }

  it('offers an add button on a provider entry to resolve, not on one that cannot be', () => {
    const f = setup([row({ provider: 'deezer', externalId: 'd1', resolve: true }), row({ title: 'Dead end' })]);
    expect(f.nativeElement.querySelectorAll('[data-testid="add-track"]').length).toBe(1);
  });

  it('resolves a provider entry before adding it', async () => {
    resolve.mockResolvedValue({ provider: 'musicbrainz', externalId: 'rec', album: { provider: 'musicbrainz', externalId: 'alb' } });
    const f = setup([row({ provider: 'deezer', externalId: 'd1', resolve: true })]);
    const add = vi.fn();
    Object.assign(f.componentInstance, { addDialog: () => ({ idle: true, add }) });
    await (f.componentInstance as unknown as { want(r: PopularTrack, i: number): Promise<void> }).want(f.componentInstance.tracks()[0]!, 0);
    expect(resolve).toHaveBeenCalledWith(expect.objectContaining({ kind: 'recording', provider: 'deezer', externalId: 'd1', artist: 'Band' }));
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ externalId: 'alb', recording: { externalId: 'rec', albumExternalId: 'alb' } }));
  });

  it('tells the album and artist apart, and keeps the album the server gave', async () => {
    resolve.mockResolvedValue({ provider: 'musicbrainz', externalId: 'rec' });
    const f = setup([row({ provider: 'deezer', externalId: 'd1', resolve: true, albumTitle: 'LP', albumExternalId: 'alb0' })]);
    const add = vi.fn();
    Object.assign(f.componentInstance, { addDialog: () => ({ idle: true, add }) });
    await (f.componentInstance as unknown as { want(r: PopularTrack, i: number): Promise<void> }).want(f.componentInstance.tracks()[0]!, 0);
    expect(resolve).toHaveBeenCalledWith(expect.objectContaining({ artist: 'Band', album: { title: 'LP' } }));
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ externalId: 'alb0' }));
  });

  it('says so when the track resolves without an album', async () => {
    resolve.mockResolvedValue({ provider: 'musicbrainz', externalId: 'rec' });
    const f = setup([row({ provider: 'deezer', externalId: 'd1', resolve: true })]);
    const add = vi.fn();
    Object.assign(f.componentInstance, { addDialog: () => ({ idle: true, add }) });
    await (f.componentInstance as unknown as { want(r: PopularTrack, i: number): Promise<void> }).want(f.componentInstance.tracks()[0]!, 0);
    expect(add).not.toHaveBeenCalled();
    expect(error).toHaveBeenCalled();
  });

  it('drops a second tap while the first resolves', async () => {
    let done!: (v: unknown) => void;
    resolve.mockReturnValue(new Promise((r) => (done = r)));
    const f = setup([row({ provider: 'deezer', externalId: 'd1', resolve: true })]);
    Object.assign(f.componentInstance, { addDialog: () => ({ idle: true, add: vi.fn() }) });
    const want = f.componentInstance as unknown as { want(r: PopularTrack, i: number): Promise<void> };
    const first = want.want(f.componentInstance.tracks()[0]!, 0);
    await want.want(f.componentInstance.tracks()[0]!, 0);
    expect(resolve).toHaveBeenCalledTimes(1);
    done({ provider: 'musicbrainz', externalId: 'rec' });
    await first;
  });
});
