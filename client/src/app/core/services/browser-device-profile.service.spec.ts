import { TestBed } from '@angular/core/testing';
import { Capacitor } from '@capacitor/core';
import { vi } from 'vitest';
import { BrowserDeviceProfileService } from './browser-device-profile.service';
import { DeviceService } from './device.service';
import { PlayerSettingsService } from './player-settings.service';
import { ServerConfigService } from './server-config.service';
import { SystemInfoService } from './system-info.service';
import { AuthService } from './auth.service';

/** Minimal DI graph, only the members `buildProfile()` actually reads. */
function configure(
  device: Pick<DeviceService, 'isTv' | 'tvPlatform' | 'isDesktopNative'> &
    Partial<Pick<DeviceService, 'isIosNative'>>,
  auth: Pick<AuthService, 'hasServerFeature'> = { hasServerFeature: () => true },
  isNative = false,
) {
  TestBed.configureTestingModule({
    providers: [
      BrowserDeviceProfileService,
      { provide: DeviceService, useValue: { isIosNative: () => false, ...device } },
      { provide: PlayerSettingsService, useValue: { get: () => ({ forceDisableHdr: false }) } },
      { provide: ServerConfigService, useValue: { isNative } },
      { provide: SystemInfoService, useValue: { systemName: () => '' } },
      { provide: AuthService, useValue: auth },
    ],
  });
  return TestBed.inject(BrowserDeviceProfileService);
}

/** mpv's own lists, as the desktop shell reports them. */
function withMpv(service: BrowserDeviceProfileService, decoders = MPV_DECODERS, demuxers = MPV_DEMUXERS) {
  const internals = service as unknown as { mpv: unknown; cachedProfile: unknown };
  internals.mpv = { decoders, demuxers };
  internals.cachedProfile = null;
}
const MPV_DECODERS = [
  'h264', 'hevc', 'av1', 'vp9', 'vp8', 'mpeg1video', 'mpeg2video', 'mpeg4', 'vc1', 'wmv3', 'theora',
  'aac', 'ac3', 'eac3', 'opus', 'flac', 'alac', 'mp3', 'dts', 'truehd', 'vorbis', 'mp2',
  'pcm_s16le', 'pcm_s24le', 'pcm_bluray',
];
const MPV_DEMUXERS = ['mov', 'matroska', 'webm', 'mpegts', 'avi', 'flv', 'mpeg', 'asf', 'ogg'];

describe('BrowserDeviceProfileService, cropsBlackBarsLocally', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('is true for a plain web browser, the Shaka path crops via CSS transform', () => {
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    expect(service.getProfile().cropsBlackBarsLocally).toBe(true);
  });

  it('is true for the desktop shell, mpv crops at the VO', () => {
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => true,
    } as DeviceService);
    expect(service.getProfile().cropsBlackBarsLocally).toBe(true);
  });

  it('is false for webOS, it keeps the server crop', () => {
    const service = configure({
      isTv: () => true,
      tvPlatform: () => 'webos',
      isDesktopNative: () => false,
    } as DeviceService);
    expect(service.getProfile().cropsBlackBarsLocally).toBe(false);
  });
});

describe('BrowserDeviceProfileService, cropsBlackBarsLocally on Tizen', () => {
  const tizen = { isTv: () => true, tvPlatform: () => 'tizen', isDesktopNative: () => false } as DeviceService;

  afterEach(() => {
    TestBed.resetTestingModule();
    delete (window as unknown as { webapis?: unknown }).webapis;
  });

  it('is true when AVPlay exposes setVideoRoi', () => {
    (window as unknown as { webapis: unknown }).webapis = { avplay: { setVideoRoi: () => {} } };
    expect(configure(tizen).getProfile().cropsBlackBarsLocally).toBe(true);
  });

  it('is false when the firmware has no setVideoRoi', () => {
    (window as unknown as { webapis: unknown }).webapis = { avplay: {} };
    expect(configure(tizen).getProfile().cropsBlackBarsLocally).toBe(false);
  });

  it('never claims Dolby Vision, even when the WebView says it decodes dvh1', () => {
    (window as unknown as { webapis: unknown }).webapis = {
      avplay: {},
      avinfo: { isHdrTvSupport: () => true },
    };
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockReturnValue('probably');
    const profile = configure(tizen).getProfile();
    expect(profile.dolbyVisionProfiles ?? []).toEqual([]);
    expect(profile.supportsDolbyVision).toBe(false);
  });
});

describe('BrowserDeviceProfileService, cropsBlackBarsLocally on Capacitor', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  function nativeService(nativeVideo: Record<string, unknown> | null) {
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    const internals = service as unknown as { nativeVideo: unknown; cachedProfile: unknown };
    internals.nativeVideo = nativeVideo;
    internals.cachedProfile = null;
    return service;
  }

  const caps = { videoCodecs: ['h264'], hevcMain10: false, av1Main10: false, containers: ['mp4'] };

  it('is true once the plugin reports cropsBlackBars', () => {
    const service = nativeService({ ...caps, cropsBlackBars: true });
    expect(service.getProfile().cropsBlackBarsLocally).toBe(true);
    expect(service.nativeCropsBlackBars()).toBe(true);
  });

  it('is false when the plugin build does not report the capability', () => {
    const service = nativeService(caps);
    expect(service.getProfile().cropsBlackBarsLocally).toBe(false);
    expect(service.nativeCropsBlackBars()).toBe(false);
  });

  it('is false before the capabilities probe resolves', () => {
    const service = nativeService(null);
    expect(service.getProfile().cropsBlackBarsLocally).toBe(false);
  });
});

describe('BrowserDeviceProfileService, native codec levels', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  const caps = {
    videoCodecs: ['h264', 'hevc'],
    hevcMain10: true,
    av1Main10: false,
    containers: ['mp4'],
  };

  function nativeProfile(platform: string, avc = /avc1\.(42E01E|42001E|42001F|640028|640029)/) {
    vi.stubGlobal('MediaSource', {
      isTypeSupported: (t: string) =>
        avc.test(t) || /hvc1\.\d\.\d\.L(120|123|150|153)\.B0/.test(t),
    });
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    vi.spyOn(Capacitor, 'getPlatform').mockReturnValue(platform as never);
    const internals = service as unknown as { nativeVideo: unknown; cachedProfile: unknown };
    internals.nativeVideo = caps;
    internals.cachedProfile = null;
    return service.getProfile();
  }

  it('iOS keeps the probed maxLevel of each codec the plugin reports', () => {
    const conditions = nativeProfile('ios').codecConditions ?? [];
    expect(conditions.find((c) => c.codec === 'h264')?.maxLevel).toBe(41);
    expect(conditions.find((c) => c.codec === 'hevc')?.maxLevel).toBe(153);
  });

  it('iOS probes H.264 past 4.1 when the decoder accepts level 4.2 and above', () => {
    const conditions = nativeProfile('ios', /avc1\.(42E01E|42001E|42001F|640028|640029|64002A|640032|640033)/).codecConditions ?? [];
    expect(conditions.find((c) => c.codec === 'h264')?.maxLevel).toBe(51);
  });

  it('Android leaves the level to the plugin', () => {
    const conditions = nativeProfile('android').codecConditions ?? [];
    expect(conditions.find((c) => c.codec === 'h264')?.maxLevel).toBeUndefined();
    expect(conditions.find((c) => c.codec === 'hevc')?.maxLevel).toBeUndefined();
  });
});

describe('BrowserDeviceProfileService: switchesDirectPlayAudio', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('sends the real browser probe for a plain web browser', () => {
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    expect(service.getProfile().switchesDirectPlayAudio).toBe(
      'audioTracks' in HTMLMediaElement.prototype,
    );
  });

  it('is false for Firefox, whose audioTracks does not switch the audible track', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0',
    );
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    expect(service.getProfile().switchesDirectPlayAudio).toBe(false);
  });

  it('is undefined for native mobile: an absent key already reads as true on the backend', () => {
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    // After construction, so the native capability probes never start.
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    expect(service.getProfile().switchesDirectPlayAudio).toBeUndefined();
  });

  it('is undefined for the desktop shell', () => {
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => true,
    } as DeviceService);
    expect(service.getProfile().switchesDirectPlayAudio).toBeUndefined();
  });

  it('is undefined for a TV engine', () => {
    const service = configure({
      isTv: () => true,
      tvPlatform: () => 'tizen',
      isDesktopNative: () => false,
    } as DeviceService);
    expect(service.getProfile().switchesDirectPlayAudio).toBeUndefined();
  });
});

describe('BrowserDeviceProfileService: container detection', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
    delete (globalThis as unknown as { MediaSource?: unknown }).MediaSource;
  });

  it('lists mp4/webm when isTypeSupported rejects the bare mime but accepts a codec string', () => {
    (globalThis as unknown as { MediaSource: unknown }).MediaSource = {
      isTypeSupported: (mime: string) => mime.includes('codecs='),
    };
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    const containers = service.getProfile().directPlayProfiles[0].containers;
    expect(containers).toContain('mp4');
    expect(containers).toContain('webm');
  });

  it('falls back to canPlayType with a codec string when MediaSource is absent', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation(
      (mime: string) => (mime.includes('codecs=') ? 'probably' : ''),
    );
    const service = configure({
      isTv: () => false,
      tvPlatform: () => null,
      isDesktopNative: () => false,
    } as DeviceService);
    expect(service.getProfile().directPlayProfiles[0].containers).toContain('mp4');
  });
});

describe('BrowserDeviceProfileService: dolbyVisionProfiles gating', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });
  const device = {
    isTv: () => false,
    tvPlatform: () => null,
    isDesktopNative: () => false,
  } as DeviceService;

  it('omits the field entirely when the server has not advertised deviceProfileExtensions', () => {
    const service = configure(device, { hasServerFeature: () => false });
    expect(service.getProfile().dolbyVisionProfiles).toBeUndefined();
  });

  it('omits an empty list even when the server advertises deviceProfileExtensions', () => {
    const service = configure(device, { hasServerFeature: () => true });
    expect(service.getProfile().dolbyVisionProfiles).toBeUndefined();
  });

  it('sends a non-empty list once the server advertises deviceProfileExtensions', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockReturnValue('probably');
    vi.stubGlobal('matchMedia', () => ({ matches: true }));
    const service = configure(device, { hasServerFeature: () => true });
    expect(service.getProfile().dolbyVisionProfiles).toEqual([5, 8, 10]);
    vi.unstubAllGlobals();
  });

  it('desktop declares what mpv decodes: Hi10P H.264, VC-1, MPEG-2 transport files, PCM and MP2', () => {
    const desktopDevice = { ...device, isDesktopNative: () => true } as DeviceService;
    const service = configure(desktopDevice, { hasServerFeature: () => true });
    withMpv(service);
    const profile = service.getProfile();
    const dp = profile.directPlayProfiles[0];
    expect(dp.containers).toEqual(expect.arrayContaining(['m2ts', 'mts', 'mpg', 'wmv']));
    expect(dp.videoCodecs).toEqual(expect.arrayContaining(['vc1', 'wmv3', 'mpeg1video']));
    expect(dp.audioCodecs).toEqual(expect.arrayContaining(['mp2', 'pcm_s16le', 'pcm_s24le', 'pcm_bluray']));
    const h264 = profile.codecConditions.find((c) => c.codec === 'h264');
    expect(h264?.maxBitDepth).toBe(10);
    expect(h264?.profiles).toContain('high 10');
  });

  it('adds profile 7 for the desktop shell, mpv decodes raw dual-layer P7', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockReturnValue('probably');
    vi.stubGlobal('matchMedia', () => ({ matches: true }));
    const desktopDevice = { ...device, isDesktopNative: () => true } as DeviceService;
    const service = configure(desktopDevice, { hasServerFeature: () => true });
    expect(service.getProfile().dolbyVisionProfiles).toEqual([5, 8, 10, 7]);
    expect(service.getProfile().supportsDolbyVision).toBe(true);
    vi.unstubAllGlobals();
  });

  it('still lists profile 7 on an SDR desktop display (mpv tone-maps locally)', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockReturnValue('probably');
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    const desktopDevice = { ...device, isDesktopNative: () => true } as DeviceService;
    const service = configure(desktopDevice, { hasServerFeature: () => true });
    expect(service.getProfile().dolbyVisionProfiles).toEqual([7]);
    // 5/8 still require a real HDR display; only 7 bypasses supportsHdr.
    expect(service.getProfile().supportsDolbyVision).toBe(false);
    vi.unstubAllGlobals();
  });

  it('stays pessimistic (7 only) on Windows desktop before the capability bridge answers', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Electron/30.0.0',
    );
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    const desktopDevice = { ...device, isDesktopNative: () => true } as DeviceService;
    const service = configure(desktopDevice, { hasServerFeature: () => true });
    // No bridge is wired up in this test, so the constructor's probe never
    // resolves — the pessimistic default holds, same as a bridge that answers
    // canReshapeDolbyVision: false.
    expect(service.getProfile().dolbyVisionProfiles).toEqual([7]);
    expect(service.getProfile().supportsDolbyVision).toBe(false);
    vi.unstubAllGlobals();
  });

  it('does not force 5/8 on a non-Windows desktop', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Electron/30.0.0',
    );
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    const desktopDevice = { ...device, isDesktopNative: () => true } as DeviceService;
    const service = configure(desktopDevice, { hasServerFeature: () => true });
    expect(service.getProfile().dolbyVisionProfiles).toEqual([7]);
    vi.unstubAllGlobals();
  });

  it('drops 5/8 on Windows desktop once mpv reports it fell back off gpu-next', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Electron/30.0.0',
    );
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    (window as unknown as { fliksDesktop: unknown }).fliksDesktop = {
      getPlayerCapabilities: () => Promise.resolve({ canReshapeDolbyVision: false }),
    };
    try {
      const desktopDevice = { ...device, isDesktopNative: () => true } as DeviceService;
      const service = configure(desktopDevice, { hasServerFeature: () => true });
      // Flush the constructor's getPlayerCapabilities() microtask before reading.
      await Promise.resolve();
      await Promise.resolve();
      expect(service.getProfile().dolbyVisionProfiles).toEqual([7]);
    } finally {
      delete (window as unknown as { fliksDesktop?: unknown }).fliksDesktop;
      vi.unstubAllGlobals();
    }
  });

  it('lists 5/7/8 on Windows desktop once the bridge confirms it can reshape', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Electron/30.0.0',
    );
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    (window as unknown as { fliksDesktop: unknown }).fliksDesktop = {
      getPlayerCapabilities: () => Promise.resolve({ canReshapeDolbyVision: true }),
    };
    try {
      const desktopDevice = { ...device, isDesktopNative: () => true } as DeviceService;
      const service = configure(desktopDevice, { hasServerFeature: () => true });
      await service.whenDesktopProbed();
      expect(service.getProfile().dolbyVisionProfiles).toEqual([5, 7, 8]);
      expect(service.getProfile().supportsDolbyVision).toBe(true);
    } finally {
      delete (window as unknown as { fliksDesktop?: unknown }).fliksDesktop;
      vi.unstubAllGlobals();
    }
  });
});

describe('BrowserDeviceProfileService: subtitle capabilities per platform', () => {
  afterEach(() => TestBed.resetTestingModule());

  /** [platform, device overrides, isNative, renders bitmaps, sideloads text in direct play] */
  const platforms = [
    ['web', {}, false, false, true],
    ['android', {}, true, true, true],
    ['ios', { isIosNative: () => true }, true, false, false],
    ['desktop', { isDesktopNative: () => true }, true, true, true],
    ['androidtv', { tvPlatform: () => 'androidtv', isTv: () => true }, true, true, true],
    ['tizen', { tvPlatform: () => 'tizen', isTv: () => true }, true, false, true],
  ] as const;

  it.each(platforms)('%s', (_name, device, isNative, bitmaps, sideloads) => {
    const service = configure(
      { isTv: () => false, tvPlatform: () => null, isDesktopNative: () => false, ...device } as unknown as DeviceService,
      { hasServerFeature: () => true },
      isNative,
    );
    const profile = service.getProfile();
    expect(profile.supportsImageSubtitles).toBe(bitmaps);
    expect(service.engineTraits().sideloadsDirectPlaySubtitles).toBe(sideloads);
    expect(profile).not.toHaveProperty('sideloadsDirectPlaySubtitles');
  });
});

describe('BrowserDeviceProfileService: supportsMuxedAudioRendition gating', () => {
  afterEach(() => TestBed.resetTestingModule());
  const ios = {
    isTv: () => false,
    tvPlatform: () => null,
    isDesktopNative: () => false,
    isIosNative: () => true,
  } as DeviceService;
  const web = {
    isTv: () => false,
    tvPlatform: () => null,
    isDesktopNative: () => false,
  } as DeviceService;

  it('is sent by iOS once the server advertises muxedAudioRendition', () => {
    const service = configure(ios, { hasServerFeature: () => true }, true);
    expect(service.getProfile().supportsMuxedAudioRendition).toBe(true);
  });

  it('is omitted for an older server, which 400s on an unknown field', () => {
    const service = configure(ios, { hasServerFeature: () => false }, true);
    expect(service.getProfile().supportsMuxedAudioRendition).toBeUndefined();
  });

  it('is never sent by the web (Shaka) engine', () => {
    const service = configure(web, { hasServerFeature: () => true });
    expect(service.getProfile().supportsMuxedAudioRendition).toBeUndefined();
  });
});

describe('BrowserDeviceProfileService: Android TV audio passthrough', () => {
  afterEach(() => TestBed.resetTestingModule());
  const nativeAudio = {
    codecs: ['aac', 'ac3'],
    maxChannels: 6,
    channelsByCodec: { aac: 8, ac3: 6 },
    passthrough: { codecs: ['ac3', 'eac3', 'dts', 'truehd'], maxChannels: 8 },
  };
  const profileFor = (tvPlatform: 'androidtv' | null, audio: Record<string, unknown> = nativeAudio) => {
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    const service = configure(
      { isTv: () => tvPlatform !== null, tvPlatform: () => tvPlatform, isDesktopNative: () => false } as DeviceService,
      undefined,
      true,
    );
    (service as unknown as { nativeAudio: unknown }).nativeAudio = audio;
    return service.getProfile();
  };

  it('advertises the sink bitstreams with their channels on Android TV', () => {
    const p = profileFor('androidtv');
    expect(p.directPlayProfiles[0].audioCodecs).toEqual(
      expect.arrayContaining(['aac', 'ac3', 'eac3', 'dts', 'truehd']),
    );
    expect(p.audioChannelsByCodec).toMatchObject({ aac: 8, dts: 8, truehd: 8, eac3: 8 });
  });

  it('leaves a phone on the decoder list', () => {
    const p = profileFor(null);
    expect(p.directPlayProfiles[0].audioCodecs).not.toContain('dts');
    expect(p.audioChannelsByCodec).toEqual({ aac: 8, ac3: 6 });
  });

  it('keeps today profile when the build predates passthrough', () => {
    const { passthrough: _p, ...old } = nativeAudio;
    expect(profileFor('androidtv', old).directPlayProfiles[0].audioCodecs).not.toContain('dts');
  });

  it('keeps today profile when the sink reports no passthrough', () => {
    const none = profileFor('androidtv', { ...nativeAudio, passthrough: { codecs: [], maxChannels: 2 } });
    expect(none.directPlayProfiles[0].audioCodecs).toEqual(['aac', 'ac3']);
    expect(none.audioChannelsByCodec).toEqual({ aac: 8, ac3: 6 });
  });

  it('is plain on request, and offersPassthrough tells whether it would differ', () => {
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    const service = configure(
      { isTv: () => true, tvPlatform: () => 'androidtv', isDesktopNative: () => false } as DeviceService,
      undefined,
      true,
    );
    (service as unknown as { nativeAudio: unknown }).nativeAudio = nativeAudio;
    expect(service.offersPassthrough()).toBe(true);
    expect(service.getProfile().directPlayProfiles[0].audioCodecs).toContain('dts');
    const plain = service.getProfile({ passthrough: false });
    expect(plain.directPlayProfiles[0].audioCodecs).toEqual(['aac', 'ac3']);
    expect(plain.audioChannelsByCodec).toEqual({ aac: 8, ac3: 6 });
  });
});

describe('BrowserDeviceProfileService, extra sample entries', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('claims only the entries the browser demuxer accepts', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((type: string) =>
      /avc3|hev1|dvhe/.test(type) ? '' : 'probably',
    );
    const device = { isTv: () => false, tvPlatform: () => null, isDesktopNative: () => false };
    const profile = configure(device as DeviceService).getProfile();
    const codecs = profile.directPlayProfiles[0].videoCodecs;
    expect(codecs).toEqual(expect.arrayContaining(['avc1', 'hvc1', 'dvh1', 'dav1']));
    expect(codecs).not.toEqual(expect.arrayContaining(['avc3']));
    expect(codecs).not.toEqual(expect.arrayContaining(['hev1']));
    expect(codecs).not.toEqual(expect.arrayContaining(['dvhe']));
  });

  it('claims every entry on the desktop shell, mpv demuxes them all', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockReturnValue('');
    const device = { isTv: () => false, tvPlatform: () => null, isDesktopNative: () => true };
    const service = configure(device as DeviceService);
    withMpv(service);
    const codecs = service.getProfile().directPlayProfiles[0].videoCodecs;
    expect(codecs).toEqual(expect.arrayContaining(['avc3', 'hev1', 'dvh1', 'dvhe', 'dav1']));
  });
});

describe('BrowserDeviceProfileService: TV codec detection', () => {
  const tv = (tvPlatform: 'tizen' | 'webos' | 'vega') =>
    configure({ isTv: () => true, tvPlatform: () => tvPlatform, isDesktopNative: () => false } as DeviceService);

  afterEach(() => {
    TestBed.resetTestingModule();
    delete (window as any).webapis;
    delete (globalThis as unknown as { MediaSource?: unknown }).MediaSource;
  });

  it('declares AV1 and the panel levels on Tizen from the Samsung APIs, not the MSE probe', () => {
    (globalThis as unknown as { MediaSource: unknown }).MediaSource = {
      isTypeSupported: (mime: string) => !mime.includes('av01'),
    };
    (window as any).webapis = {
      systeminfo: { isSupportedVideoCodec: (c: string) => c === 'AV1' || c === 'HEVC' || c === 'H264' },
      productinfo: { isUdPanelSupported: () => true, is8KPanelSupported: () => false },
    };
    const profile = tv('tizen').getProfile();
    expect(profile.directPlayProfiles[0].videoCodecs).toContain('av1');
    const cond = (c: string) => profile.codecConditions.find((x) => x.codec === c);
    expect(cond('av1')).toMatchObject({ maxBitDepth: 10 });
    expect(cond('h264')?.maxLevel).toBe(51);
    expect(cond('hevc')?.maxLevel).toBe(153);
  });

  it('leaves AV1 out on Tizen when the API says no or is missing', () => {
    (globalThis as unknown as { MediaSource: unknown }).MediaSource = { isTypeSupported: () => true };
    expect(tv('tizen').getProfile().directPlayProfiles[0].videoCodecs).not.toContain('av1');
  });

  it('probes AV1 on webOS, whose MSE is the playback pipeline', () => {
    (globalThis as unknown as { MediaSource: unknown }).MediaSource = { isTypeSupported: () => true };
    expect(tv('webos').getProfile().directPlayProfiles[0].videoCodecs).toContain('av1');
  });

  it('keeps the browser channel caps on Vega, whose WebView downmixes itself', () => {
    expect(tv('vega').getProfile().audioChannelsByCodec).toEqual({ aac: 8, opus: 8, flac: 8 });
  });

  it('caps Opus and FLAC at stereo on both TVs', () => {
    for (const p of ['tizen', 'webos'] as const) {
      expect(tv(p).getProfile().audioChannelsByCodec).toEqual({ opus: 2, flac: 2 });
      TestBed.resetTestingModule();
    }
  });
});

describe('BrowserDeviceProfileService, the audio-files entry', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('is part of every profile, after the video entry, so a device sends one profile whatever it plays', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((m) => (m === 'audio/mpeg' ? 'probably' : ''));
    const service = configure({ isTv: () => false, tvPlatform: () => null, isDesktopNative: () => false } as DeviceService);
    const list = service.getProfile().directPlayProfiles;
    expect(list.at(-1)).toEqual({ containers: ['mp3'], videoCodecs: [], audioCodecs: ['mp3'] });
    expect(service.getProfile()).toEqual(service.getProfile());
  });

  it('leaves the audio codecs of the video entry alone for track selection', () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((m) => (m === 'audio/flac' ? 'probably' : ''));
    const service = configure({ isTv: () => false, tvPlatform: () => null, isDesktopNative: () => false } as DeviceService);
    expect(service.playableAudioCodecs()).not.toContain('flac');
  });
});
