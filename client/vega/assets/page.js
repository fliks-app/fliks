const STORAGE_KEY = 'fliks_server_url';
/** A launch that has not connected by then shows the form instead of a frozen splash. */
const SPLASH_MAX_MS = 3000;
const ERRORS = { unreachable: 'setup.test_error', outdated: 'setup.server_outdated' };

const lang = navigator.language.slice(0, 2);
document.documentElement.lang = lang in I18N ? lang : 'en';
const t = (key) => I18N[document.documentElement.lang][key];
for (const el of document.querySelectorAll('[data-i18n]')) el.textContent = t(el.dataset.i18n);

const input = document.getElementById('url');
const button = document.getElementById('connect');
const error = document.getElementById('error');
const post = (message) => window.ReactNativeWebView.postMessage(message);

const saved = localStorage.getItem(STORAGE_KEY);
const changing = location.search.startsWith('?change');
/** Addresses still to try, the first one being probed; empty when idle. */
let candidates = [];

function setCandidates(next) {
  candidates = next;
  button.setAttribute('aria-busy', String(next.length > 0));
  if (next.length) post(`probe ${next[0]}`);
}

function connect(address) {
  const base = address.trim().replace(/\/+$/, '');
  if (!base || /^https?:$/.test(base)) return;
  error.hidden = true;
  const url = /^https?:\/\//i.test(base) ? base : `http://${base}`;
  setCandidates([url, ...(/^http:/i.test(url) ? [url.replace(/^http:/i, 'https:')] : [])]);
}

function fail(result) {
  setCandidates([]);
  error.textContent = t(ERRORS[result]);
  error.hidden = false;
  post('ready');
}

window.onProbe = (url, result) => {
  if (url !== candidates[0]) return;
  if (result === 'ok') {
    localStorage.setItem(STORAGE_KEY, url);
    location.replace(url);
  } else if (result === 'unreachable' && candidates.length > 1) setCandidates(candidates.slice(1));
  else fail(result);
};

const submit = () => {
  if (!candidates.length) connect(input.value);
};
button.addEventListener('click', submit);
// The on-screen keyboard's OK sends Enter, which does not submit a form here.
input.addEventListener('keydown', (e) => {
  if (e.key === 'Enter') submit();
});
input.addEventListener('input', () => {
  setCandidates([]);
  error.hidden = true;
});

document.addEventListener('keydown', (e) => {
  if (e.key === 'GoBack' || e.keyCode === 27) {
    e.preventDefault();
    if (candidates.length) setCandidates([]);
    else if (changing && saved) location.replace(saved);
    else post('exit');
  } else if (e.key === 'ArrowDown') {
    e.preventDefault();
    button.focus();
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    input.focus();
  }
});

input.value = saved ?? 'http://';
// Focusing the field can open the keyboard over the page.
(saved ? button : input).focus();
if (saved && !changing) {
  connect(saved);
  setTimeout(() => post('ready'), SPLASH_MAX_MS);
} else post('ready');
