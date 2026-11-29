import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import type { AudioOutput } from '../../../core/services/audio-player/audio-output';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { KaraokeService } from '../../../core/services/karaoke/karaoke.service';
import { KaraokeWaitComponent } from './karaoke-wait';

const output = () => ({ karaokeHold: signal(false), uiPlaying: signal(false), toggle: vi.fn(), setStemMode: vi.fn() });

function create(remote?: ReturnType<typeof output>) {
  const local = output();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({ karaoke: { preparing_pct: 'Preparing {{pct}} %' } }) } } }),
      { provide: AudioPlayerService, useValue: local },
      { provide: KaraokeService, useValue: { prepPct: signal(40) } },
    ],
  });
  const f = TestBed.createComponent(KaraokeWaitComponent);
  if (remote) f.componentRef.setInput('output', remote as unknown as AudioOutput);
  f.detectChanges();
  const el = f.nativeElement as HTMLElement;
  return { f, local, wait: () => el.querySelector('[data-testid="karaoke-waiting"]'), button: () => el.querySelector<HTMLButtonElement>('[data-testid="karaoke-play-original"]') };
}

describe('KaraokeWaitComponent', () => {
  it('shows only while the output holds, stems or not, and plays the original once', async () => {
    const { f, local, wait, button } = create();
    expect(wait()).toBeNull();
    local.karaokeHold.set(true);
    await f.whenStable();
    expect(wait()!.textContent).toContain('Preparing 40 %');
    button()!.click();
    expect(local.toggle).toHaveBeenCalledTimes(1);
    expect(local.setStemMode).not.toHaveBeenCalled();
    local.uiPlaying.set(true);
    button()!.click();
    expect(local.toggle).toHaveBeenCalledTimes(1);
  });

  it("follows another device's hold in remote view", async () => {
    const remote = output();
    const { f, local, wait, button } = create(remote);
    local.karaokeHold.set(true);
    await f.whenStable();
    expect(wait()).toBeNull();
    remote.karaokeHold.set(true);
    await f.whenStable();
    button()!.click();
    expect(remote.toggle).toHaveBeenCalledTimes(1);
  });
});
