#!/usr/bin/env node
/**
 * Bundle the Angular webOS build into an `.ipk`.
 *
 * Uses `ares-package` from `@webos-tools/cli` (run through npx). The
 * resulting `.ipk` is sideloadable on LG TVs in developer mode, and is
 * the same artifact format that goes through LG Content Manager for
 * Smart Hub publication.
 */
import { existsSync, mkdirSync, copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { execSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, resolve, relative } from 'node:path';
import { downlevelCss, assertDownlevelled } from '../postcss/downlevel-css.mjs';
import { lowerTvJs } from '../scripts/lower-tv-js.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const clientRoot = resolve(here, '..');
const repoRoot = resolve(clientRoot, '..');

const distBrowser = resolve(clientRoot, 'dist/client/browser');
if (!existsSync(distBrowser)) {
  console.error(
    `[webos] missing ${distBrowser}. Run \`npm run webos:compile\` first.`,
  );
  process.exit(1);
}

const stage = resolve(clientRoot, 'dist/webos-stage');
execSync(`rm -rf "${stage}" && mkdir -p "${stage}"`, { stdio: 'inherit' });
execSync(`cp -R "${distBrowser}/." "${stage}/"`, { stdio: 'inherit' });
await lowerTvJs(stage);

// TVs older than Chromium 111 (webOS 6 to 24) can't parse the modern sheet: give them the Tizen
// downlevel. `document.write` keeps the link parser-inserted, so it still blocks the first render.
const indexPath = resolve(stage, 'index.html');
const index = readFileSync(indexPath, 'utf8');
const link = index.match(/<link rel="stylesheet" href="(styles-[^"]+)\.css">/);
if (!link) {
  console.error('[webos] no styles-*.css <link> in index.html');
  process.exit(1);
}
const [tag, name] = link;
const legacy = await downlevelCss(readFileSync(resolve(stage, `${name}.css`), 'utf8'), `${name}.css`);
assertDownlevelled(legacy, `${name}.legacy.css`);
writeFileSync(resolve(stage, `${name}.legacy.css`), legacy);
const loader =
  `<script>document.write('<link rel="stylesheet" href="${name}' + ` +
  `(CSS.supports('color', 'oklch(0 0 0)') ? '' : '.legacy') + '.css">');</script>`;
writeFileSync(indexPath, index.replace(tag, loader));

// Sync appinfo.json's version with package.json so a single `npm version
// patch` keeps both Capacitor / Tizen / webOS aligned without touching
// three files manually.
const pkg = JSON.parse(readFileSync(resolve(clientRoot, 'package.json'), 'utf8'));
const appInfoPath = resolve(here, 'appinfo.json');
const appInfo = JSON.parse(readFileSync(appInfoPath, 'utf8'));
// ares-package only accepts N.N.N, so a pre-release ships under its release number.
appInfo.version = (pkg.version ?? appInfo.version).split(/[-+]/)[0];
// LG only serves a 1920x1080 package to UHD models; FHD models need a
// 1280x720 one. Same bundle either way - styles.css keys the 10-foot scale
// on the viewport width, not the OS.
const resolution = process.env.WEBOS_RESOLUTION;
if (resolution) appInfo.resolution = resolution;
writeFileSync(resolve(stage, 'appinfo.json'), JSON.stringify(appInfo, null, 2));

const iconSrc = resolve(here, 'icon.png');
const iconFallback = resolve(clientRoot, 'public/icons/icon-512x512.png');
copyFileSync(existsSync(iconSrc) ? iconSrc : iconFallback, resolve(stage, 'icon.png'));

// Optional 1920x1080 loading splash (appinfo `splashBackground`). Only staged
// when present so the IPK stays valid even if the asset hasn't been generated.
const splashSrc = resolve(here, 'splash.png');
if (existsSync(splashSrc)) copyFileSync(splashSrc, resolve(stage, 'splash.png'));

const distDir = resolve(clientRoot, resolution ? `dist/webos-${resolution}` : 'dist');
mkdirSync(distDir, { recursive: true });
// Run on demand, pinned: the CLI ships a shrinkwrap with vulnerable transitive deps, so it stays out of the lockfile.
const ARES_CLI = '@webos-tools/cli@3.2.6';
// Angular's optimizer already minified the bundle; `-n` (`--no-minify`, unlisted in --help) skips a
// second terser pass.
execSync(`npx --yes -p ${ARES_CLI} ares-package -n -o "${distDir}" "${stage}"`, {
  stdio: 'inherit',
  cwd: clientRoot,
});

console.log(`[webos] .ipk written under ${relative(repoRoot, distDir)}/`);
