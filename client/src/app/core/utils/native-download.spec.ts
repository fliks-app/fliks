import { beforeEach, describe, expect, it, vi } from 'vitest';

const fs = vi.hoisted(() => ({
  getUri: vi.fn(async (o: { path: string }) => ({ uri: `file:///data/${o.path}` })),
}));
const ft = vi.hoisted(() => ({
  remove: vi.fn(async () => undefined),
  handler: null as ((e: unknown) => void) | null,
  download: vi.fn(async (_o: unknown) => ({})),
  addListener: vi.fn(async (_n: string, h: (e: unknown) => void) => {
    ft.handler = h;
    return { remove: ft.remove };
  }),
}));
vi.mock('@capacitor/filesystem', () => ({ Filesystem: fs }));
vi.mock('@capacitor/core', () => ({ registerPlugin: () => ft }));

import { downloadToFile } from './native-download';

const Directory = { Cache: 'CACHE', Data: 'DATA' } as never as Record<'Cache' | 'Data', import('@capacitor/filesystem').Directory>;

describe('downloadToFile', () => {
  beforeEach(() => vi.clearAllMocks());

  it('downloads to the file URI', async () => {
    const uri = await downloadToFile('https://x/f', 'share/a.mkv', Directory.Cache);
    expect(fs.getUri).toHaveBeenCalledWith({ path: 'share/a.mkv', directory: Directory.Cache });
    expect(ft.download).toHaveBeenCalledWith({ url: 'https://x/f', path: 'file:///data/share/a.mkv' });
    expect(uri).toBe('file:///data/share/a.mkv');
  });

  it('reports the progress of its own URL only, then removes the listener', async () => {
    const seen: number[][] = [];
    ft.download.mockImplementationOnce(async () => {
      ft.handler?.({ url: 'https://other', bytes: 1, total: 2 });
      ft.handler?.({ url: 'https://x/f', bytes: 5, total: 10 });
      ft.handler?.({ url: 'https://x/f', bytes: 7, total: -1 });
      return {};
    });
    await downloadToFile('https://x/f', 'a', Directory.Data, (b, t) => seen.push([b, t]));
    expect(seen).toEqual([[5, 10]]);
    expect(ft.remove).toHaveBeenCalledOnce();
  });

  it('removes the listener when the download fails', async () => {
    ft.download.mockRejectedValueOnce(new Error('boom'));
    await expect(downloadToFile('https://x/f', 'a', Directory.Data, () => undefined)).rejects.toThrow('boom');
    expect(ft.remove).toHaveBeenCalledOnce();
  });
});
