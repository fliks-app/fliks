// Fails when the locale files disagree on keys, a key is referenced nowhere, or French punctuation can wrap.
// References are searched in the client, the server (error ids, QoE reasons) and the native shells (push text).
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..', '..');
const LANGS = ['en', 'fr', 'de', 'es', 'it', 'pt'];
const SOURCE_DIRS = ['client/src', 'client/ios', 'client/android/app/src', 'client/vega', 'appletv/Sources', 'server/crates', 'desktop', 'cast-receiver'];
const SOURCE_EXT = /\.(ts|html|swift|kt|java|rs|mjs|js)$/;
const SKIP_DIR = /(^|\/)(node_modules|target|build|dist|Pods|\.angular)(\/|$)/;

function flatten(obj, prefix = '', out = new Map()) {
  for (const [k, v] of Object.entries(obj)) {
    if (v && typeof v === 'object') flatten(v, `${prefix}${k}.`, out);
    else out.set(`${prefix}${k}`, v);
  }
  return out;
}

function* walk(dir) {
  let entries;
  try {
    entries = readdirSync(dir);
  } catch {
    return;
  }
  for (const name of entries) {
    const p = join(dir, name);
    if (SKIP_DIR.test(p)) continue;
    if (statSync(p).isDirectory()) yield* walk(p);
    else if (SOURCE_EXT.test(name) && !/\.(spec|test)\./.test(name)) yield p;
  }
}

const locales = Object.fromEntries(
  LANGS.map((l) => [l, flatten(JSON.parse(readFileSync(join(root, 'client/public/i18n', `${l}.json`), 'utf8')))]),
);
let failed = false;

for (const l of LANGS.slice(1)) {
  const missing = [...locales.en.keys()].filter((k) => !locales[l].has(k));
  const extra = [...locales[l].keys()].filter((k) => !locales.en.has(k));
  for (const k of missing) console.error(`${l}: missing ${k}`);
  for (const k of extra) console.error(`${l}: extra ${k}`);
  if (missing.length || extra.length) failed = true;
}

let text = '';
let rust = '';
for (const dir of SOURCE_DIRS) {
  for (const f of walk(join(root, dir))) {
    const source = readFileSync(f, 'utf8') + '\n';
    if (f.endsWith('.rs')) rust += source;
    else text += source;
  }
}

// A key built at run time shows as `'prefix.'`, `'prefix_'`, `` `prefix.${``, Rust `format!("prefix.{` or Swift `"prefix.\(`.
// Rust counts only with `{` or as a const: a quoted `table.` there is SQL, not a key.
const prefixList = [
  ...text.matchAll(/['"`]([a-zA-Z][a-zA-Z0-9_.]*[._])(?:['"`]|\$\{|\{|\\\()/g),
  ...rust.matchAll(/"([a-zA-Z][a-zA-Z0-9_.]*[._])\{/g),
  ...rust.matchAll(/&str = "([a-zA-Z][a-zA-Z0-9_.]*[._])";/g),
].map((m) => m[1]);
text += rust;

// `x + '.suffix'` with no literal before it hides the key from this sweep: spell the full key.
// Only a suffix that ends a locale key can hide one.
const concatenated = [...text.matchAll(/(?<![\w'"`.)\]]|\+\s*)[a-zA-Z_][\w.]*(?:\([^()]*\))?\s*\+\s*['"](\.[a-zA-Z][\w.]*)['"]/g)].filter((m) =>
  [...locales.en.keys()].some((k) => k.endsWith(m[1])),
);
for (const m of concatenated) console.error(`concatenated key: ${m[0]}`);
if (concatenated.length) failed = true;

// `${key}_confirm` uses the suffixed key of every literal `key`.
const suffixes = [...text.matchAll(/`\$\{[\w.]+\}([._]\w+)`/g)].map((m) => m[1]);

// Whole dotted words: `x.delete` is not used by `x.delete_file`.
const words = new Set(text.match(/[\w-]+(?:\.[\w-]+)+/g));
const written = (k) => (k.includes('.') ? words.has(k) : text.includes(k));

const unused = [...locales.en.keys()].filter((key) => {
  const base = key.replace(/_(one|other)$/, '');
  return (
    !written(base) &&
    !written(key) &&
    !prefixList.some((p) => key.startsWith(p)) &&
    !suffixes.some((s) => base.endsWith(s) && written(base.slice(0, -s.length)))
  );
});
for (const k of unused) console.error(`unused: ${k}`);
if (unused.length) failed = true;

// A key handed whole to the translator must exist; `x.` and `x_` are run-time prefixes.
const KEY = `['"]([a-z]\\w*(?:\\.\\w+)*\\.\\w*[a-zA-Z0-9])['"]`;
const handed = new RegExp(`(?:\\binstant\\(\\s*${KEY})|(?:${KEY}\\s*\\|\\s*translate)`, 'g');
const known = [...locales.en.keys()];
const absent = new Set(
  [...text.matchAll(handed)]
    .map((m) => m[1] ?? m[2])
    .filter((key) => !known.some((k) => k === key || k.startsWith(`${key}.`) || k.startsWith(`${key}_`))),
);
for (const k of absent) console.error(`not in the locale files: ${k}`);
if (absent.size) failed = true;

// French puts a non-breaking space before : ; ? ! » and after «, so the sign never starts a line.
const loose = [...locales.fr].filter(([, v]) => typeof v === 'string' && / [:;?!»](?![\w/])|« /.test(v));
for (const [k] of loose) console.error(`fr: breakable space around punctuation in ${k}`);
if (loose.length) failed = true;

console.log(`${locales.en.size} keys, ${unused.length} unused`);
process.exit(failed ? 1 : 0);
