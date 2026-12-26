import { promises as fsp } from 'node:fs';
import path from 'node:path';

/** False: the file is gone. Rejects when that cannot be told, as on a disk that is not mounted. */
export async function fileExists(file: string): Promise<boolean> {
  try {
    await fsp.stat(file);
    return true;
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== 'ENOENT') throw e;
    // Gone only if its folder is still there to have lost it.
    await fsp.stat(path.dirname(file));
    return false;
  }
}
