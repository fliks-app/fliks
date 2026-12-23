import { InjectionToken, inject } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { desktopDownloaderOrNull } from '../../plugins/desktop-downloader.bridge';
import { DesktopDownloadTransport } from './desktop-download-transport';
import { NativeDownloadTransport } from './native-download-transport';
import { WebDownloadTransport } from './web-download-transport';
import type { VideoTransport } from './download-transport';

/** The one place a platform's video transport is picked. */
export const VIDEO_TRANSPORT = new InjectionToken<VideoTransport>('video-download-transport', {
  providedIn: 'root',
  factory: () => {
    if (desktopDownloaderOrNull()) return inject(DesktopDownloadTransport);
    return Capacitor.isNativePlatform() ? inject(NativeDownloadTransport) : inject(WebDownloadTransport);
  },
});
