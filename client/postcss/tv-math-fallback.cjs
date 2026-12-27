/** `min()` / `max()` / `clamp()` need Chromium 79: older TVs get one plain argument, the original moves into `@supports`. */
const parser = require('postcss-value-parser');

const MATH = /\b(?:min|max|clamp)\(/;
// What resolves to 0 or to the whole container on a TV is the bound, not the size.
const BOUND = /env\(|--safe-|--keyboard|,\s*0(?:px|rem)?\s*\)|^[\d.]+%$/;

const splitArgs = (nodes) => {
  const args = [''];
  for (const n of nodes) {
    if (n.type === 'div' && n.value === ',') args.push('');
    else args[args.length - 1] += parser.stringify(n);
  }
  return args.map((a) => a.trim());
};

const plain = (value) =>
  parser(value)
    .walk((n) => {
      if (n.type !== 'function' || !['min', 'max', 'clamp'].includes(n.value)) return;
      const args = splitArgs(n.nodes);
      const pick = n.value === 'clamp' ? args[1] : (args.find((a) => !BOUND.test(a)) ?? args[0]);
      n.value = 'calc';
      n.nodes = parser(plain(pick)).nodes;
      n.before = n.after = '';
      return false;
    })
    .toString();

module.exports = () => ({
  postcssPlugin: 'tv-math-fallback',
  OnceExit(root, { AtRule }) {
    const rules = [];
    root.walkRules((rule) => {
      if (!/keyframes$/.test(rule.parent.name ?? '')) rules.push(rule);
    });
    for (const rule of rules) {
      const decls = rule.nodes.filter((d) => d.type === 'decl' && MATH.test(d.value));
      if (!decls.length) continue;
      const modern = rule.clone({ nodes: [] });
      for (const d of decls) {
        modern.append(d.clone());
        d.value = plain(d.value);
      }
      rule.after(new AtRule({ name: 'supports', params: '(width:max(1px,1px))', nodes: [modern] }));
    }
  },
});
module.exports.postcss = true;
