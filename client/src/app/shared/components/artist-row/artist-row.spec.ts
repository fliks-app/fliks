import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { ArtistRowComponent } from './artist-row';

describe('ArtistRowComponent', () => {
  function render(artists: { key: string; title: string; cover: string | null; personId?: number | null }[]) {
    TestBed.configureTestingModule({ providers: [provideRouter([]), provideTranslateService()] });
    const f = TestBed.createComponent(ArtistRowComponent);
    f.componentRef.setInput('heading', 'Similar');
    f.componentRef.setInput('artists', artists);
    f.detectChanges();
    return f;
  }

  it('renders nothing for an empty list', () => {
    expect(render([]).nativeElement.querySelector('[data-testid=artist-row]')).toBeNull();
  });

  it('emits the picked artist and links held ones to the library', () => {
    const a = { key: 'a', title: 'Alpha', cover: null, personId: 4 };
    const f = render([a, { key: 'b', title: 'Beta', cover: null }]);
    const picked: unknown[] = [];
    f.componentInstance.pick.subscribe((x) => picked.push(x));
    f.nativeElement.querySelector('button').click();
    expect(picked).toEqual([a]);
    expect(f.nativeElement.querySelectorAll('a[href="/artists/4"]').length).toBe(1);
    expect(f.nativeElement.querySelectorAll('a').length).toBe(1);
  });
});
