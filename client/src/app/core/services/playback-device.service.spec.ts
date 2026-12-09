import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it } from 'vitest';
import { AirPlayService } from './airplay.service';
import { CastService } from './cast.service';
import { DeviceService } from './device.service';
import { LocalNetworkService } from './local-network.service';
import { PlaybackDevice } from './playback-device.service';
import { PlaybackSession } from './playback/playback-session';
import { RemoteService } from './remote.service';

function setup(o: { tv?: boolean; castAvailable?: boolean; blocked?: boolean; refused?: boolean; airplay?: boolean; airplayActive?: boolean; targets?: string[]; movable?: boolean; away?: boolean } = {}) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService(),
      { provide: DeviceService, useValue: { isTv: () => !!o.tv, isTouch: () => false } },
      { provide: CastService, useValue: { isAvailable: signal(!!o.castAvailable), discoveryBlocked: signal(!!o.blocked) } },
      { provide: LocalNetworkService, useValue: { refused: signal(!!o.refused) } },
      { provide: AirPlayService, useValue: { available: signal(!!o.airplay), routeActive: signal(!!o.airplayActive), videoActive: signal(false) } },
      { provide: RemoteService, useValue: { targets: signal((o.targets ?? []).map((targetId) => ({ targetId }))), observedCast: () => null, observedTarget: () => null } },
      { provide: PlaybackSession, useValue: { isLocal: () => !o.away, observing: () => false, kind: () => 'local', deviceName: () => null, canMoveTo: () => o.movable ?? true } },
    ],
  });
  return TestBed.inject(PlaybackDevice);
}

describe('PlaybackDevice.canPick', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('is false with nothing to pick, and on a TV', () => {
    expect(setup().canPick()).toBe(false);
    TestBed.resetTestingModule();
    expect(setup({ tv: true, castAvailable: true }).canPick()).toBe(false);
  });

  it('holds for a reachable receiver, AirPlay, or a device it can move to', () => {
    for (const o of [{ castAvailable: true }, { airplay: true }, { targets: ['a#1'] }]) {
      expect(setup(o).canPick()).toBe(true);
      TestBed.resetTestingModule();
    }
  });

  it('ignores remote devices it cannot move to', () => {
    expect(setup({ targets: ['a#1'], movable: false }).canPick()).toBe(false);
  });

  it('keeps the entry while playback is on another device, with nothing else to pick', () => {
    const device = setup({ away: true });
    expect(device.canPick()).toBe(true);
    expect(device.connected()).toBe(true);
  });

  it('counts any remote device in the top bar, which selects rather than moves', () => {
    const device = setup({ targets: ['a#1'], movable: false });
    expect(device.canPick(false)).toBe(true);
    expect(device.canPick()).toBe(false);
  });

  it('tints only when playback is elsewhere or on AirPlay', () => {
    expect(setup().connected()).toBe(false);
  });

  it('offers the unblock entry until the permission is refused for good', () => {
    expect(setup({ blocked: true }).canPick()).toBe(true);
    TestBed.resetTestingModule();
    expect(setup({ blocked: true, refused: true }).canPick()).toBe(false);
  });

  it('counts an AirPlay route as a connected device', () => {
    expect(setup({ airplayActive: true }).connected()).toBe(true);
  });
});
