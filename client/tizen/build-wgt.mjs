#!/usr/bin/env node
/** Stages the Angular Tizen build into an unsigned `.wgt` (sideload in developer mode).
 *  Store publication signs it with `tizen package` and a Samsung profile, see README.md. */
import { readFileSync, writeFileSync, readdirSync, existsSync, copyFileSync } from 'node:fs';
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
    `[tizen] missing ${distBrowser}. Run \`npm run tizen:build\` first.`,
  );
  process.exit(1);
}

const stage = resolve(clientRoot, 'dist/tizen-stage');
execSync(`rm -rf "${stage}" && mkdir -p "${stage}"`, { stdio: 'inherit' });
execSync(`cp -R "${distBrowser}/." "${stage}/"`, { stdio: 'inherit' });
await lowerTvJs(stage);

// The TV floor is Tizen 6.0 (Chromium 76), which predates cascade layers, `:is`/`:where`,
// `:has`, `:focus-visible`, logical properties, `oklch()`/`color-mix()`,
// container queries, and `@starting-style`. Run the downlevel pass on every
// `styles-*.css` chunk now so the WGT contains parser-friendly CSS.
const stylesFiles = readdirSync(stage).filter((f) => /^styles-.*\.css$/.test(f));
for (const f of stylesFiles) {
  const p = resolve(stage, f);
  const before = readFileSync(p, 'utf8');
  const after = await downlevelCss(before, p);
  assertDownlevelled(after, f);
  writeFileSync(p, after);
  console.log(`[tizen] downlevelled ${f}: ${before.length} → ${after.length} bytes`);
}
console.log('[tizen] CSS downlevel guard passed');

// On file:// the lazy `media="print" onload` stylesheet is fetched after the router moved the URL,
// 404s and leaves the page unstyled: make it render-blocking.
{
  const indexPath = resolve(stage, 'index.html');
  if (existsSync(indexPath)) {
    const before = readFileSync(indexPath, 'utf8');
    let after = before.replace(
      /<link rel="stylesheet" href="([^"]+)" media="print" onload="this\.media='all'">/g,
      '<link rel="stylesheet" href="$1">',
    );
    if (after !== before) {
      console.log('[tizen] forced render-blocking <link rel="stylesheet"> in index.html');
    }
    // Inject the Tizen WebAPIs bootstrap. `$WEBAPIS` is a magic prefix
    // that only Tizen's WebView expands at load time, populating
    // `window.webapis.*` (avplay, avinfo, …). The tag is added here
    // — not in src/index.html — so dev/web/Cast builds don't try to
    // load the path and trip the strict-MIME-type check in Chromium.
    if (!after.includes('$WEBAPIS/webapis/webapis.js')) {
      after = after.replace(
        '</head>',
        '  <script src="$WEBAPIS/webapis/webapis.js"></script>\n</head>',
      );
      console.log('[tizen] injected $WEBAPIS/webapis/webapis.js bootstrap');
    }
    if (after !== before) writeFileSync(indexPath, after, 'utf8');
  }
}

const configXml = resolve(here, 'config.xml');
const iconSrc = resolve(here, 'icon.png');
const iconFallback = resolve(clientRoot, 'public/icons/icon-512x512.png');
// Tizen widget versions are N.N.N, so a pre-release ships under its release number.
writeFileSync(
  resolve(stage, 'config.xml'),
  readFileSync(configXml, 'utf8').replace(/(<widget\b[^>]*\sversion=")([0-9.]+)[-+][^"]*"/, '$1$2"'),
);
copyFileSync(existsSync(iconSrc) ? iconSrc : iconFallback, resolve(stage, 'icon.png'));

const pkg = JSON.parse(readFileSync(resolve(clientRoot, 'package.json'), 'utf8'));
const version = pkg.version ?? '0.0.0';
const distDir = resolve(clientRoot, 'dist');
const out = resolve(distDir, `Fliks-${version}.wgt`);

execSync(`rm -f "${out}"`, { stdio: 'inherit' });
// `.wgt` is a plain zip file at root level — `cd` so paths inside the
// archive are relative to the package contents, not to the repo root.
execSync(`cd "${stage}" && zip -qr "${out}" .`, { stdio: 'inherit' });

console.log(`[tizen] wrote ${relative(repoRoot, out)}`);
