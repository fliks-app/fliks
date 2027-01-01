import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { NEVER } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { AddToPlaylistService } from '../../../core/services/add-to-playlist.service';
import { LikesApiService } from '../../../core/services/api/likes-api.service';
import { SharesApiService } from '../../../core/services/api/shares-api.service';
import { SocialApiService } from '../../../core/services/api/social-api.service';
import { ServerVersionService } from '../../../core/services/server-version.service';
import { SseService } from '../../../core/services/sse.service';
import { TvService } from '../../../core/services/tv.service';
import { ReceivedRecommendationsCardComponent } from './received-recommendations-card';

const target = (type: string, o: object = {}) => ({ mediaId: 7, type, title: 'T', subtitle: null, posterUrl: null, inLibrary: true, ...o });
const share = (id: number, targets: object[]) => ({ id, name: 'N', message: null, from: { id: 2, username: 'bo' }, createdAt: '2027-01-01', targets });

describe('ReceivedRecommendationsCardComponent, shares', () => {
  it('skips a share with no title, and keeps the menu only where it names what was shared', async () => {
    const received = [
      share(1, []),
      share(2, [target('movie', { liked: true })]),
      share(3, [target('movie', { inLibrary: false })]),
      share(4, [target('album', { itemId: 9 })]),
      share(5, [target('series', { itemId: 9 })]),
    ];
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideRouter([]),
        provideTranslateService({ lang: 'en' }),
        { provide: SocialApiService, useValue: { receivedRecommendations: vi.fn().mockResolvedValue([]) } },
        { provide: SharesApiService, useValue: { received: vi.fn().mockResolvedValue(received) } },
        { provide: ServerVersionService, useValue: { supports: () => true } },
        { provide: SseService, useValue: { on: () => NEVER } },
        { provide: AddToPlaylistService, useValue: {} },
        { provide: LikesApiService, useValue: {} },
        { provide: TvService, useValue: { isTv: () => false } },
      ],
    });
    const fixture = TestBed.createComponent(ReceivedRecommendationsCardComponent);
    fixture.detectChanges();
    await vi.waitFor(() => expect(fixture.componentInstance.items().length).toBeGreaterThan(0));
    const items = fixture.componentInstance.items();
    expect(items.map((i) => [i.shareId, i.menu, i.episodeId])).toEqual([
      [2, true, null],
      [3, false, null],
      [4, false, null],
      [5, true, 9],
    ]);
    expect(items.find((i) => i.shareId === 2)!.liked).toBe(true);
  });
});
