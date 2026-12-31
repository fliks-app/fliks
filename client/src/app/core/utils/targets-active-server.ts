/** True for the API of the server the app is signed into: a relative `/api`
 *  path, or an absolute URL under the configured base. */
export function targetsActiveServer(url: string, base: string): boolean {
  if (!url.includes('/api')) return false;
  if (!/^https?:\/\//i.test(url)) return true;
  if (!base) return false;
  try {
    return new URL(url).origin === new URL(base).origin;
  } catch {
    return false;
  }
}
