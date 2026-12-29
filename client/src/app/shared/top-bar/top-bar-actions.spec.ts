import { NO_ERRORS_SCHEMA, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslatePipe, provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { AppUpdateService } from '../../core/services/app-update.service';
import { DeviceService } from '../../core/services/device.service';
import { PlaybackDevice } from '../../core/services/playback-device.service';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { TvRemoteService } from '../../core/services/tv-remote.service';
import { TopBarActionsComponent } from './top-bar-actions';
import { TopBarButtonComponent } from './top-bar-button';

async function setup(o: { isTv?: boolean; away?: boolean; update?: boolean } = {}) {
  const openPlayer = vi.fn();
  TestBed.configureTestingModule({
    providers: [
      provideTranslateService({ lang: 'en' }),
      { provide: DeviceService, useValue: { isTv: signal(!!o.isTv) } },
      { provide: AppUpdateService, useValue: { available: signal(!!o.update) } },
      { provide: TvRemoteService, useValue: { tv: signal(null) } },
      { provide: PlaybackDevice, useValue: { name: signal('Salon') } },
      {
        provide: PlaybackSession,
        useValue: { playingAway: signal(!!o.away), kind: signal('cast'), nowPlaying: signal({ title: 'Dune' }), openPlayer },
      },
    ],
  }).overrideComponent(TopBarActionsComponent, { set: { imports: [TranslatePipe, TopBarButtonComponent], schemas: [NO_ERRORS_SCHEMA] } });
  const fixture = TestBed.createComponent(TopBarActionsComponent);
  await fixture.whenStable();
  return { fixture, openPlayer, root: fixture.nativeElement as HTMLElement };
}

describe('TopBarActionsComponent', () => {
  it('leaves the connection chip out on TV, which has the strip', async () => {
    expect((await setup({ isTv: true })).root.querySelector('app-connection-chip')).toBeNull();
    TestBed.resetTestingModule();
    expect((await setup()).root.querySelector('app-connection-chip')).not.toBeNull();
  });

  it('swaps the picker for a chip that opens the player while something plays away', async () => {
    const { root, openPlayer } = await setup({ away: true });
    const chip = root.querySelector('button')!;
    expect(chip.textContent).toContain('Dune');
    expect(chip.classList).toContain('btn-sm');
    expect(root.querySelector('app-remote-picker')).toBeNull();
    chip.click();
    expect(openPlayer).toHaveBeenCalled();
  });

  it('marks an available update with a bare dot and asks for its dialog', async () => {
    const { fixture, root } = await setup({ update: true });
    const asked = vi.fn();
    fixture.componentInstance.updateRequested.subscribe(asked);
    expect(root.querySelector('.badge')!.textContent!.trim()).toBe('');
    root.querySelector('button')!.click();
    expect(asked).toHaveBeenCalled();
  });
});
