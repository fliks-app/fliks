import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';

// The esbuild Angular builds with; a second copy could drift from it.
const { transform } = createRequire(createRequire(import.meta.url).resolve('@angular/build'))('esbuild');

/** Lowers a staged TV build to Chromium 76: Angular's chunk optimizer ignores `BROWSERSLIST` and writes `?.` / `??=` back. */
export const lowerTvJs = (stage) =>
  Promise.all(
    readdirSync(stage, { recursive: true })
      .filter((f) => /\.m?js$/.test(f))
      .map(async (f) => {
        const path = resolve(stage, f);
        const { code } = await transform(readFileSync(path, 'utf8'), {
          target: 'chrome76',
          minifySyntax: true,
          minifyWhitespace: true,
          legalComments: 'inline',
        });
        writeFileSync(path, code);
      }),
  );
