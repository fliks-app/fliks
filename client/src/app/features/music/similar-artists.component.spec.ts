import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { MusicApiService } from '../../core/services/api/music-api.service';
import type { SimilarArtist } from '../../core/services/api/music.models';
import { ToastService } from '../../core/services/toast.service';
import { SimilarArtistsComponent } from './similar-artists.component';

const artist = (over: Partial<SimilarArtist> = {}): SimilarArtist => ({
  name: 'Alpha', provider: 'musicbrainz', externalId: 'm1', imageUrl: null, personId: null, resolve: false, ...over,
});

describe('SimilarArtistsComponent', () => {
  const api = { similarArtists: vi.fn(), resolve: vi.fn() };

  async function render(list: SimilarArtist[]) {
    api.similarArtists.mockResolvedValue(list);
    TestBed.configureTestingModule({
      providers: [provideRouter([]), provideTranslateService(), { provide: MusicApiService, useValue: api }, { provide: ToastService, useValue: { error: vi.fn() } }],
    });
    const f = TestBed.createComponent(SimilarArtistsComponent);
    f.componentRef.setInput('mbid', 'abc');
    f.detectChanges();
    await f.whenStable();
    f.detectChanges();
    return f;
  }

  it('shows nothing when there are none', async () => {
    const f = await render([]);
    expect(f.nativeElement.querySelector('[data-testid=artist-row]')).toBeNull();
  });

  it('opens a held artist in the library and a resolved one in the catalog', async () => {
    const f = await render([artist({ personId: 7 }), artist({ name: 'Beta', provider: 'deezer', externalId: 'd2', resolve: true })]);
    const nav = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    api.resolve.mockResolvedValue({ provider: 'musicbrainz', externalId: 'm2' });
    const buttons = f.nativeElement.querySelectorAll('app-person-avatar-card a');
    buttons[0].click();
    expect(nav).toHaveBeenCalledWith(['/artists', 7]);
    buttons[1].click();
    await f.whenStable();
    expect(nav).toHaveBeenCalledWith(['/discover/artist', 'musicbrainz', 'm2']);
  });

  it('resolves a provider artist once while the first tap is in flight', async () => {
    const f = await render([artist({ name: 'Beta', provider: 'deezer', externalId: 'd2', resolve: true })]);
    vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    let done!: (v: unknown) => void;
    api.resolve.mockReset();
    api.resolve.mockReturnValue(new Promise((r) => (done = r)));
    const button = f.nativeElement.querySelector('app-person-avatar-card a');
    button.click();
    button.click();
    f.detectChanges();
    expect(api.resolve).toHaveBeenCalledTimes(1);
    expect(button.closest('app-person-avatar-card').getAttribute('aria-busy')).toBe('true');
    done({ provider: 'musicbrainz', externalId: 'm2' });
    await f.whenStable();
  });
});
