#!/usr/bin/env node
/** Generates the assets shared with the rest of the repo, then builds one `.vpkg` per architecture. */
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const client = resolve(here, '..');
const assets = resolve(here, 'assets');
const debug = process.argv.includes('--debug');

const LANGS = ['en', 'fr', 'de', 'es', 'it', 'pt'];
const KEYS = ['subtitle', 'server_url', 'server_url_hint', 'connect', 'test_error', 'server_outdated'];
const i18n = Object.fromEntries(
  LANGS.map((lang) => {
    const { setup } = JSON.parse(readFileSync(resolve(client, `public/i18n/${lang}.json`), 'utf8'));
    return [lang, Object.fromEntries(KEYS.map((k) => [`setup.${k}`, setup[k]]))];
  }),
);
writeFileSync(resolve(assets, 'i18n.js'), `const I18N = ${JSON.stringify(i18n)};\n`);

copyFileSync(resolve(client, 'public/fliks-logo-ondark.svg'), resolve(assets, 'logo.svg'));
mkdirSync(resolve(assets, 'image'), { recursive: true });
// Fire TV crops the square icon to a wide tile, hence its own file with margins.
copyFileSync(resolve(here, 'icon.png'), resolve(assets, 'image/icon.png'));

// The system reads the splash as a one-frame animation, zipped with its descriptor.
const raw = resolve(assets, 'raw');
rmSync(raw, { recursive: true, force: true });
mkdirSync(resolve(raw, '_loop'), { recursive: true });
copyFileSync(resolve(client, 'webos/splash.png'), resolve(raw, '_loop/loop00000.png'));
writeFileSync(resolve(raw, 'desc.txt'), '1920 1080 30\nc 0 0 _loop\n');
execFileSync('zip', ['-qrm', 'SplashScreenImages.zip', '_loop', 'desc.txt'], { cwd: raw, stdio: 'inherit' });

// The Appstore wants a growing integer: 7.7.2 -> 7007002. A pre-release keeps its release number.
const version = JSON.parse(readFileSync(resolve(client, 'package.json'), 'utf8')).version.split(/[-+]/)[0];
const [major, minor, patch] = version.split('.').map(Number);
const build = major * 1_000_000 + minor * 1_000 + patch;

execFileSync(
  'npm',
  ['run', debug ? 'build:debug' : 'build', '--', '--build-version', version, '--build-number', String(build)],
  { cwd: here, stdio: 'inherit' },
);

const variant = debug ? 'debug' : 'release';
mkdirSync(resolve(client, 'dist'), { recursive: true });
for (const arch of ['armv7', 'aarch64', 'x86_64']) {
  const name = `Fliks-${version}-vega-${arch}${debug ? '-debug' : ''}.vpkg`;
  copyFileSync(resolve(here, `build/${arch}-${variant}/fliks-vega_${arch}.vpkg`), resolve(client, 'dist', name));
  console.log(`[vega] client/dist/${name}`);
}
