import { registerPlugin, type PluginListenerHandle } from '@capacitor/core';
import type { Directory } from '@capacitor/filesystem';

interface FileDownloadPlugin {
  /** Downloads `url` to the file URI `path`, which appears only once complete. */
  download(o: { url: string; path: string }): Promise<void>;
  /** `total` is -1 when the server sends no length. */
  addListener(event: 'progress', cb: (e: { url: string; bytes: number; total: number }) => void): Promise<PluginListenerHandle>;
}
const FileDownload = registerPlugin<FileDownloadPlugin>('FileDownload');

/** Downloads `url` into a Filesystem directory on the native apps; `onProgress` gets bytes and a known total. Returns the file URI. */
export async function downloadToFile(
  url: string,
  path: string,
  directory: Directory,
  onProgress?: (bytes: number, total: number) => void,
): Promise<string> {
  const { Filesystem } = await import('@capacitor/filesystem');
  const { uri } = await Filesystem.getUri({ path, directory });
  const listener = onProgress
    ? await FileDownload.addListener('progress', (e) => {
        if (e.url === url && e.total > 0) onProgress(e.bytes, e.total);
      })
    : null;
  try {
    await FileDownload.download({ url, path: uri });
  } finally {
    await listener?.remove();
  }
  return uri;
}
