import { Capacitor } from '@capacitor/core';
import type { PlaybackEngine } from './playback-engine';
import { isTizenAvplayAvailable } from './tizen-avplay';

export type EngineSurfaceKind = 'shaka' | 'webos' | 'tizen' | 'native' | 'desktop';

export interface EngineSurface {
  engine: PlaybackEngine;
  kind: EngineSurfaceKind;
  /**
   * The decoder paints on its own plane behind the WebView rather than into the
   * page's `<video>`. Everything above it has to stay transparent or the picture
   * reads as black, and the page's `<video>` is dead weight.
   */
  usesNativeSurface: boolean;
}

const NATIVE_SURFACE: ReadonlySet<EngineSurfaceKind> = new Set(['tizen', 'native', 'desktop']);

export function usesNativeSurface(kind: EngineSurfaceKind): boolean {
  return NATIVE_SURFACE.has(kind);
}

/** Which engine this platform plays with, before any per-feature wiring. The
 *  two probes are parameters so a test can state a platform instead of faking
 *  one. */
export function engineSurfaceKind(opts: {
  tvPlatform: string | null;
  isDesktopNative: boolean;
  hasTizenAvplay?: boolean;
  isCapacitorNative?: boolean;
}): EngineSurfaceKind {
  if (opts.hasTizenAvplay ?? isTizenAvplayAvailable()) return 'tizen';
  if (opts.tvPlatform === 'webos') return 'webos';
  if (opts.isCapacitorNative ?? Capacitor.isNativePlatform()) return 'native';
  if (opts.isDesktopNative) return 'desktop';
  return 'shaka';
}

/**
 * Prepares the page for the engine and answers where it should attach. Every
 * clause here has been a bug on its own: a page left opaque over the decoder's
 * plane, a `<video>` left visible above it, the transparency hook never set.
 */
export function applySurfaceContract(
  kind: EngineSurfaceKind,
  video: HTMLVideoElement,
  container?: HTMLElement | null,
): HTMLElement {
  if (!usesNativeSurface(kind)) return video;
  video.style.display = 'none';
  showEngineSurface();
  return container ?? video.parentElement!;
}

/** Clears the page over the decoder's plane. */
export function showEngineSurface(): void {
  document.documentElement.classList.add('native-player-active');
}

/** Undoes {@link showEngineSurface}. */
export function releaseEngineSurface(): void {
  document.documentElement.classList.remove('native-player-active');
}

let shakaChunk: Promise<typeof import('./shaka-engine')> | null = null;

/** A failed fetch is not kept, so the next launch retries the chunk. */
function shakaModule(): Promise<typeof import('./shaka-engine')> {
  return (shakaChunk ??= import('./shaka-engine').catch((e) => {
    shakaChunk = null;
    throw e;
  }));
}

/** Starts the Shaka chunk download early; a failure surfaces in {@link createEngineSurface}. */
export function preloadShakaEngine(): void {
  shakaModule().catch(() => {});
}

/** Loaded on demand: Shaka is ~780 KB that no native or TV engine needs. */
async function engineFor(kind: EngineSurfaceKind): Promise<PlaybackEngine> {
  switch (kind) {
    case 'tizen':
      return new (await import('./tizen-engine')).TizenEngine();
    case 'webos':
      return new (await import('./webos-engine')).WebOsEngine();
    case 'native':
      return new (await import('./native-engine')).NativeEngine();
    case 'desktop':
      return new (await import('./desktop-engine')).DesktopEngine();
    default:
      return new (await shakaModule()).ShakaEngine();
  }
}

/** Both players go through here, so the contract cannot be half-applied. */
export async function createEngineSurface(opts: {
  kind: EngineSurfaceKind;
  video: HTMLVideoElement;
  container?: HTMLElement | null;
  /** A live channel, whose requests the server never holds. */
  live?: boolean;
}): Promise<EngineSurface> {
  const engine = await engineFor(opts.kind);
  engine.serverHoldsRequests = !opts.live;
  const target = applySurfaceContract(opts.kind, opts.video, opts.container);
  await engine.init(target);
  return { engine, kind: opts.kind, usesNativeSurface: usesNativeSurface(opts.kind) };
}
