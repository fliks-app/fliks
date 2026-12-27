// Asks Chromium to compile each script whole on its background thread. Compiled lazily, a page's functions freeze its first
// opening, on every launch of the Android app: the WebView keeps no compiled code for bundled files.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const HINT = '//# allFunctionsCalledOnLoad\n';
const browser = join(process.argv[2] ?? 'dist/client', 'browser');
const scripts = readdirSync(browser).filter((f) => /^(main|chunk)-.*\.js$/.test(f));
if (!scripts.some((f) => f.startsWith('main-'))) throw new Error('compile-hints: no main script');

for (const file of scripts) {
  const path = join(browser, file);
  const src = readFileSync(path, 'utf8');
  if (!src.startsWith(HINT)) writeFileSync(path, HINT + src);
}
console.log(`compile-hints: ${scripts.length} scripts`);
