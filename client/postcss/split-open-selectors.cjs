/** Chromium drops a whole rule for one unknown selector in its list, so `:popover-open` (114) and `:open` (133) get their own rule. */
const RECENT = /:(popover-)?open\b/;

module.exports = () => ({
  postcssPlugin: 'split-open-selectors',
  OnceExit(root) {
    root.walkRules((rule) => {
      const recent = rule.selectors.filter((selector) => RECENT.test(selector));
      if (!recent.length || recent.length === rule.selectors.length) return;
      rule.cloneAfter({ selectors: recent });
      rule.selectors = rule.selectors.filter((selector) => !RECENT.test(selector));
    });
  },
});
module.exports.postcss = true;
