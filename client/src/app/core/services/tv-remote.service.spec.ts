import { TestBed } from '@angular/core/testing';
import { Router } from '@angular/router';
import { signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { TvRemoteService } from './tv-remote.service';
import { RemoteService, type RemoteField, type RemoteTarget } from './remote.service';
import { DeviceService } from './device.service';
import { DismissableStackService } from './dismissable-stack.service';
import { FullPlayerState } from './playback/full-player-state';
import { ToastService } from './toast.service';

const field = (id: string): RemoteField => ({ id, kind: 'search', secret: false, text: '' });

function tv(targetId: string, over: Partial<RemoteTarget> = {}, screen: Partial<NonNullable<RemoteTarget['screen']>> = {}): RemoteTarget {
  return {
    targetId, userAgent: null, deviceName: targetId, systemName: null, formFactor: 'tv', tvPlatform: null, nowPlaying: null,
    actions: ['key', 'text'],
    screen: { active: true, nearby: false, field: null, ...screen },
    ...over,
  };
}

function setup(rows: RemoteTarget[] = [], touch = true) {
  const targets = signal(rows);
  const selectedTargetId = signal<string | null>(null);
  const sent: { text?: string; submit?: boolean }[] = [];
  const answers: ((sent: boolean) => void)[] = [];
  const post = vi.fn((_: string, input: { text?: string; submit?: boolean }) => {
    sent.push(input);
    return new Promise<boolean>((done) => answers.push(done));
  });
  TestBed.configureTestingModule({
    providers: [
      { provide: RemoteService, useValue: { targets, selectedTargetId, post, refreshTargets: vi.fn() } },
      { provide: DeviceService, useValue: { isTv: () => false, isTouch: () => touch } },
      { provide: Router, useValue: { routerState: { snapshot: { root: { firstChild: { routeConfig: { path: '' } } } } } } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  const service = TestBed.inject(TvRemoteService);
  const update = (...next: RemoteTarget[]) => {
    targets.set(next);
    TestBed.tick();
  };
  TestBed.tick();
  return { service, update, selectedTargetId, sent, answers };
}

describe('TvRemoteService', () => {
  it('picks the own TV chosen in Cast, else the first; never another account or a target that lists no key', () => {
    const { service, selectedTargetId } = setup([
      tv('other', { ownerUsername: 'bob' }),
      tv('old', { actions: undefined }),
      tv('off', {}, { active: false }),
      tv('a'),
      tv('b'),
    ]);
    expect(service.tv()?.targetId).toBe('a');
    selectedTargetId.set('b');
    expect(service.tv()?.targetId).toBe('b');
  });

  it('keeps the TV it drives when another one comes first', () => {
    const { service, update } = setup([tv('a')]);
    expect(service.tv()?.targetId).toBe('a');
    update(tv('b'), tv('a'));
    expect(service.tv()?.targetId).toBe('a');
    update(tv('b'));
    expect(service.tv()?.targetId).toBe('b');
  });

  it('does not open the text sheet by itself on a computer', () => {
    const { service, update } = setup([], false);
    update(tv('a', {}, { nearby: true, field: field('1') }));
    expect(service.sheet()).toBeNull();
  });

  it('opens the text sheet for a nearby field, and not again once closed', () => {
    const { service, update } = setup();
    update(tv('a', {}, { nearby: true, field: field('1') }));
    expect(service.sheet()).toBe('text');
    service.closeText();
    update(tv('a', {}, { nearby: true, field: field('1') }));
    expect(service.sheet()).toBeNull();
    update(tv('a', {}, { nearby: true, field: field('2') }));
    expect(service.sheet()).toBe('text');
    update(tv('a', {}, { nearby: true }));
    expect(service.sheet()).toBeNull();
  });

  it('opens from afar only once the remote was used, then comes back to the remote', () => {
    const { service, update } = setup();
    update(tv('a', {}, { field: field('1') }));
    expect(service.sheet()).toBeNull();
    service.openRemote();
    update(tv('a', {}, { field: field('2') }));
    expect(service.sheet()).toBe('text');
    service.closeText();
    expect(service.sheet()).toBe('remote');
    update();
    expect(service.sheet()).toBeNull();
    update(tv('a', {}, { field: field('3') }));
    expect(service.sheet()).toBeNull();
  });

  it('closes when its TV leaves, rather than drive another one', () => {
    const { service, update } = setup();
    update(tv('a'), tv('b', {}, { field: field('1') }));
    service.openRemote();
    update(tv('b', {}, { field: field('1') }));
    expect(service.tv()?.targetId).toBe('b');
    expect(service.sheet()).toBeNull();
  });

  it('presses in order, and drops a press the link held up', async () => {
    vi.useFakeTimers();
    try {
      const { service, update, sent, answers } = setup();
      update(tv('a'));
      void service.press('right');
      void service.press('ok');
      await vi.advanceTimersByTimeAsync(50);
      expect(sent).toMatchObject([{ key: 'right' }]);
      answers[0](true);
      await vi.advanceTimersByTimeAsync(0);
      expect(sent).toMatchObject([{ key: 'right' }, { key: 'ok' }]);
      void service.press('down');
      await vi.advanceTimersByTimeAsync(2_000);
      answers[1](true);
      await vi.advanceTimersByTimeAsync(0);
      expect(sent).toHaveLength(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it('stays quiet over another sheet, and while someone types on the phone', () => {
    const { service, update } = setup();
    const layers = TestBed.inject(DismissableStackService);
    const layer = () => {};
    layers.push(layer);
    update(tv('a', {}, { nearby: true, field: field('1') }));
    expect(service.sheet()).toBeNull();
    layers.remove(layer);
    const input = document.body.appendChild(document.createElement('input'));
    input.focus();
    update(tv('a', {}, { nearby: true, field: field('2') }));
    expect(service.sheet()).toBeNull();
    input.remove();
    update(tv('a', {}, { nearby: true, field: field('3') }));
    expect(service.sheet()).toBe('text');
  });

  it('stays quiet over a full player', () => {
    const { service, update } = setup();
    TestBed.inject(FullPlayerState).show('video', true);
    update(tv('a', {}, { nearby: true, field: field('1') }));
    expect(service.sheet()).toBeNull();
  });

  it('sends one text at a time, the last one, and submit drops the pending one', async () => {
    vi.useFakeTimers();
    try {
      const { service, update, sent, answers } = setup();
      update(tv('a', {}, { field: field('1') }));
      service.type('a');
      service.type('ab');
      await vi.advanceTimersByTimeAsync(120);
      expect(sent.map((c) => c.text)).toEqual(['ab']);
      service.type('abc');
      await vi.advanceTimersByTimeAsync(120);
      service.type('abcd');
      service.submit('abcde');
      expect(sent).toHaveLength(1);
      answers[0](true);
      await vi.advanceTimersByTimeAsync(200);
      expect(sent.map((c) => c.text)).toEqual(['ab', 'abcde']);
      expect(sent[1].submit).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it('says so when the text sent by OK is not accepted', async () => {
    const { service, answers } = setup([tv('a', {}, { field: field('1') })]);
    const toast = vi.spyOn(TestBed.inject(ToastService), 'error');
    service.submit('hunter2');
    answers[0](false);
    await new Promise((r) => setTimeout(r));
    expect(toast).toHaveBeenCalledWith('remote.error_command_failed');
  });
});
