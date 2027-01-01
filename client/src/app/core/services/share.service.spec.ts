import { TestBed } from '@angular/core/testing';
import { describe, expect, it } from 'vitest';
import { AuthService } from './auth.service';
import { ServerVersionService } from './server-version.service';
import { TvService } from './tv.service';
import { ShareService, itemShare, titleShare } from './share.service';

function setup({ members = false, link = false, sharingDisabled = false, server = true, tv = false } = {}) {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      { provide: AuthService, useValue: { sharingDisabled: () => sharingDisabled, user: () => ({ canShareMembers: members, canSharePublic: link }) } },
      { provide: ServerVersionService, useValue: { supports: () => server } },
      { provide: TvService, useValue: { isTv: () => tv } },
    ],
  });
  return TestBed.inject(ShareService);
}

describe('ShareService, who sees which entry and tab', () => {
  const movie = titleShare(7, 'Dune', { type: 'movie' });
  const track = itemShare(7, 'Dune', 9);

  it('keeps the plain recommendation for a user without any right', () => {
    const shares = setup();
    expect(shares.tabs(movie)).toEqual({ member: 'recommend', link: false });
    expect(shares.offers(track)).toBe(false);
  });

  it('shares with members and by link with the rights', () => {
    const shares = setup({ members: true, link: true });
    expect(shares.tabs(movie)).toEqual({ member: 'share', link: true });
    expect(shares.tabs(track)).toEqual({ member: 'share', link: true });
  });

  it('keeps the link when sharing with people is turned off', () => {
    const shares = setup({ members: true, link: true, sharingDisabled: true });
    expect(shares.tabs(movie)).toEqual({ member: null, link: true });
    expect(setup({ sharingDisabled: true }).offers(movie)).toBe(false);
  });

  it('only recommends on a server older than shares, and for a podcast', () => {
    expect(setup({ members: true, link: true, server: false }).tabs(movie)).toEqual({ member: 'recommend', link: false });
    const podcast = titleShare(7, 'Show', { type: 'podcast' });
    expect(setup({ members: true, link: true }).tabs(podcast)).toEqual({ member: 'recommend', link: false });
  });

  it('only recommends a title with nothing to play, whatever the rights', () => {
    const upcoming = titleShare(7, 'Dune', { type: 'movie', nothingToPlay: true });
    expect(setup({ members: true, link: true }).tabs(upcoming)).toEqual({ member: 'recommend', link: false });
    expect(setup({ link: true, sharingDisabled: true }).offers(upcoming)).toBe(false);
  });

  it('offers no entry on a TV', () => {
    expect(setup({ members: true, link: true, tv: true }).offers(movie)).toBe(false);
  });

  it('names the season or episode in both the share and the recommendation', () => {
    expect(titleShare(1, 'Show', { seasonId: 2 }).targets).toEqual([{ mediaId: 1, groupId: 2 }]);
    expect(titleShare(1, 'Show', { episodeId: 3 })).toMatchObject({ targets: [{ mediaId: 1, itemId: 3 }], recommend: { mediaId: 1, episodeId: 3 } });
  });
});
