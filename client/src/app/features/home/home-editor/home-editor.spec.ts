import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { HomeSettingsService, type HomeSectionKey, type ResolvedHomeSection } from '../../../core/services/home-settings.service';
import { HomeEditorComponent } from './home-editor';

const zone = (key: HomeSectionKey, visible = true) => ({ key, type: key, visible }) as ResolvedHomeSection;

describe('HomeEditorComponent', () => {
  async function setup() {
    const setOrder = vi.fn();
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService(),
        { provide: HomeSettingsService, useValue: { setOrder, optionsOpen: signal(false) } },
        { provide: ConfirmationService, useValue: {} },
      ],
    });
    const f = TestBed.createComponent(HomeEditorComponent);
    f.componentRef.setInput('zones', [zone('hero-carousel'), zone('likes'), zone('queue', false), zone('playlists')]);
    await f.whenStable();
    const saved = () => setOrder.mock.lastCall![0].map((z: ResolvedHomeSection) => (z.visible ? z.key : `(${z.key})`));
    return { editor: f.componentInstance, el: f.nativeElement as HTMLElement, saved };
  }

  it('moves a zone under the carousel, which stays first', async () => {
    const { editor, saved } = await setup();
    editor.move({ previousIndex: 0, currentIndex: 1 });
    expect(saved()).toEqual(['hero-carousel', 'playlists', 'likes', '(queue)']);
  });

  it('hides a zone, the carousel too', async () => {
    const { editor, saved } = await setup();
    editor.hide('likes');
    expect(saved()).toEqual(['hero-carousel', 'playlists', '(likes)', '(queue)']);
    editor.hide('hero-carousel');
    expect(saved()).toEqual(['likes', 'playlists', '(hero-carousel)', '(queue)']);
  });

  it('adds a hidden zone last', async () => {
    const { el, saved } = await setup();
    expect(el.querySelectorAll('.dropdown-item').length).toBe(1);
    el.querySelector<HTMLElement>('.dropdown-item')!.click();
    expect(saved()).toEqual(['hero-carousel', 'likes', 'playlists', 'queue']);
  });
});
