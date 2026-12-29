import { Component, OnDestroy, ViewContainerRef, effect, inject, provideZonelessChangeDetection, signal, viewChild } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, RouteReuseStrategy, RouterOutlet, provideRouter } from '@angular/router';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DeviceService } from '../device.service';
import { CachingReuseStrategy } from '../route-reuse.strategy';
import { OffPagePlayer, offPagePlayerGuard } from './off-page-player';

const position = signal(0);
let keeps = true;
let players: FakePlayer[] = [];

@Component({ template: '' })
class FakePlayer implements OnDestroy {
  private readonly offPage = inject(OffPagePlayer);
  file = 7;
  seen: number[] = [];
  destroyed = false;
  replaced = false;
  left = vi.fn();
  shown = vi.fn();
  private readonly detach = this.offPage.attach({
    outlivesPage: () => keeps,
    fileId: () => this.file,
    left: () => this.left(),
    shown: () => this.shown(),
  });
  private readonly ticks = effect(() => this.seen.push(position()));

  constructor() {
    players.push(this);
  }

  ngOnDestroy(): void {
    this.destroyed = true;
    this.replaced = this.offPage.replaced;
    this.detach();
  }
}

@Component({ template: 'page' })
class Page {}

@Component({ imports: [RouterOutlet], template: '<router-outlet /><div hidden><ng-container #slot /></div>' })
class Root {
  readonly slot = viewChild.required('slot', { read: ViewContainerRef });
}

describe('OffPagePlayer', () => {
  let router: Router;
  let offPage: OffPagePlayer;
  let settle: () => Promise<unknown>;

  beforeEach(async () => {
    keeps = true;
    players = [];
    position.set(0);
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideRouter([
          { path: 'watch/:mediaFileId', component: FakePlayer, canActivate: [offPagePlayerGuard], data: { player: true } },
          { path: 'watch-live/:id', component: Page, canActivate: [offPagePlayerGuard] },
          { path: '**', component: Page },
        ]),
        { provide: RouteReuseStrategy, useExisting: CachingReuseStrategy },
        { provide: DeviceService, useValue: { isTv: () => false, reducedEffects: () => false } },
      ],
    });
    const root = TestBed.createComponent(Root);
    settle = () => root.whenStable();
    await settle();
    router = TestBed.inject(Router);
    offPage = TestBed.inject(OffPagePlayer);
    offPage.mount(root.componentInstance.slot());
    await router.navigateByUrl('/watch/7');
    await router.navigateByUrl('/movies');
  });

  it('keeps the player and its effects running once its page is left', async () => {
    expect(offPage.active()).toBe(true);
    expect(players[0].destroyed).toBe(false);
    expect(players[0].left).toHaveBeenCalledOnce();
    position.set(42);
    await settle();
    expect(players[0].seen).toContain(42);
  });

  it('gives the same player back to the page of what it plays now', async () => {
    players[0].file = 8;
    await router.navigateByUrl('/watch/8');
    expect(players).toHaveLength(1);
    expect(players[0].shown).toHaveBeenCalledOnce();
    expect(offPage.active()).toBe(false);
    position.set(43);
    await settle();
    expect(players[0].seen).toContain(43);
  });

  it('leaves again after a return', async () => {
    await router.navigateByUrl('/watch/7');
    await router.navigateByUrl('/movies');
    expect(offPage.active()).toBe(true);
    expect(players[0].destroyed).toBe(false);
  });

  it.each([['/watch/9', true], ['/watch-live/1', false], ['/watch/7?party=3', true]])('closes for %s', async (url, replaced) => {
    await router.navigateByUrl(url);
    expect(players[0].destroyed).toBe(true);
    expect(players[0].replaced).toBe(replaced);
    expect(offPage.active()).toBe(false);
  });

  it('closes with the session, and on demand', () => {
    TestBed.inject(CachingReuseStrategy).clear();
    expect(players[0].destroyed).toBe(true);
    expect(players[0].replaced).toBe(false);
    expect(offPage.active()).toBe(false);
  });

  it('destroys a player that does not outlive its page', async () => {
    await router.navigateByUrl('/watch/7');
    keeps = false;
    await router.navigateByUrl('/movies');
    expect(players[0].destroyed).toBe(true);
    expect(offPage.active()).toBe(false);
  });
});
