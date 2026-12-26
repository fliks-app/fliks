import {
  SUBTITLE_COLOR_MAP,
  SUBTITLE_SHADOW_MAP,
  SUBTITLE_BG_MAP,
  domCueFontSize,
} from '../player-settings.service';
import { NATIVE_SUBTITLE_SIZE_SCALE } from '../../utils/subtitle-presets';

/** DOM subtitle overlay shared by the TV engines (AVPlay rejects HTTPS subtitle paths, webOS has no styleable cue API): fetches and paints the WebVTT itself. */

export interface VttCue {
  start: number;
  end: number;
  text: string;
  /** From the cue's `line:` setting (an SRT `{\an8}` upstream). */
  top?: boolean;
}

/** Opaque result of {@link SubtitleOverlay.load}, applied by {@link SubtitleOverlay.select}. */
export interface SubtitleHandle {
  id: number;
  cues: VttCue[];
}

type Band = 'top' | 'bottom';
const BANDS: Band[] = ['top', 'bottom'];

export class SubtitleOverlay {
  private els: Record<Band, HTMLDivElement> | null = null;
  private cues: VttCue[] = [];
  /** `prefixMaxEnd[i]` = latest end among `cues[0..i]`, bounding the backward scan for overlaps. */
  private prefixMaxEnd: number[] = [];
  /** First cue starting after the last queried time, advanced incrementally per tick. */
  private cursor = 0;
  private visible = false;
  private last: Record<Band, string> = { top: '', bottom: '' };
  private lastTime = 0;
  private bottom = '10vh';
  private top = '5vh';
  private insetRight = 0;
  private insetBottom = 0;
  /** Request counter; a handle older than the last applied selection is ignored. */
  private seq = 0;
  private applied = 0;

  /** Multiplies every preset on the ladder, so a platform can shift the whole
   *  scale without redefining the presets. */
  constructor(
    private readonly sizeScale = 1,
    private readonly idPrefix = 'fliks-tv-subtitle',
  ) {}

  /** Fetch and parse a remote WebVTT file; rejects when it cannot be loaded. */
  async load(url: string): Promise<SubtitleHandle> {
    const id = ++this.seq;
    const res = await fetch(url);
    if (!res.ok) throw new Error('VTT fetch ' + res.status);
    return { id, cues: parseVtt(await res.text()) };
  }

  /** Swap in a loaded track at once; a handle superseded by a newer selection is dropped. */
  /** Takes what `selectTextTrack` was handed: anything but a handle turns subtitles off. */
  select(track: unknown): void {
    if (!track || typeof track !== 'object') return this.clear();
    const handle = track as SubtitleHandle;
    if (handle.id < this.applied) return;
    this.applied = handle.id;
    this.cues = handle.cues;
    let max = -Infinity;
    this.prefixMaxEnd = this.cues.map((c) => (max = Math.max(max, c.end)));
    this.cursor = 0;
    this.updateAt(this.lastTime);
  }

  setVisible(visible: boolean): void {
    this.visible = visible;
    this.updateAt(this.lastTime);
  }

  clear(): void {
    this.applied = ++this.seq;
    this.visible = false;
    this.cues = [];
    this.prefixMaxEnd = [];
    this.cursor = 0;
    this.renderAll('', '');
  }

  /** Render every cue active at `timeSec` (called on every time update). */
  updateAt(timeSec: number): void {
    this.lastTime = timeSec;
    if (!this.visible || !this.cues.length) {
      this.renderAll('', '');
      return;
    }
    const { cues } = this;
    while (this.cursor < cues.length && cues[this.cursor].start <= timeSec) this.cursor++;
    while (this.cursor > 0 && cues[this.cursor - 1].start > timeSec) this.cursor--;
    const active: VttCue[] = [];
    for (let i = this.cursor - 1; i >= 0 && this.prefixMaxEnd[i] >= timeSec; i--) {
      if (cues[i].end >= timeSec) active.unshift(cues[i]);
    }
    const join = (top: boolean) =>
      active
        .filter((c) => !!c.top === top)
        .map((c) => c.text)
        .join('<br>');
    this.renderAll(join(true), join(false));
  }

  /** Same preset enums Shaka consumes from `player-settings.service`. */
  setStyle(style: {
    size?: string;
    color?: string;
    shadow?: string;
    background?: string;
    bottomMargin?: number;
    topMargin?: number;
  }): void {
    const els = this.ensureEls();
    if (!els) return;
    const all = BANDS.map((b) => els[b]);
    if (style.size) {
      const scale = NATIVE_SUBTITLE_SIZE_SCALE[style.size] ?? NATIVE_SUBTITLE_SIZE_SCALE['normal'];
      all.forEach((el) => (el.style.fontSize = domCueFontSize(scale * this.sizeScale)));
    }
    if (style.color) {
      all.forEach((el) => (el.style.color = SUBTITLE_COLOR_MAP[style.color!] ?? SUBTITLE_COLOR_MAP['white']));
    }
    if (style.shadow) {
      all.forEach((el) => (el.style.textShadow = SUBTITLE_SHADOW_MAP[style.shadow!] ?? SUBTITLE_SHADOW_MAP['drop']));
    }
    if (style.background) {
      all.forEach((el) => (el.style.background = SUBTITLE_BG_MAP[style.background!] ?? SUBTITLE_BG_MAP['transparent']));
    }
    if (typeof style.bottomMargin === 'number') {
      this.bottom = `${Math.max(0, style.bottomMargin)}vh`;
    }
    if (typeof style.topMargin === 'number') {
      this.top = `${Math.max(0, style.topMargin)}vh`;
    }
    BANDS.forEach((b) => this.place(els[b], b));
  }

  /** Keeps cues inside the part of the player a side panel or sheet leaves uncovered. */
  setInset(right: number, bottom: number): void {
    this.insetRight = right;
    this.insetBottom = bottom;
    const els = this.ensureEls();
    if (els) BANDS.forEach((b) => this.place(els[b], b));
  }

  destroy(): void {
    this.applied = ++this.seq;
    BANDS.forEach((b) => this.els?.[b].remove());
    this.els = null;
    this.cues = [];
    this.prefixMaxEnd = [];
    this.cursor = 0;
    this.visible = false;
    this.last = { top: '', bottom: '' };
  }

  private place(el: HTMLDivElement, band: Band): void {
    const top = band === 'top';
    el.style.top = top ? this.top : '';
    el.style.bottom = top ? 'auto' : this.insetBottom ? `calc(${this.bottom} + ${this.insetBottom}px)` : this.bottom;
    el.style.left = this.insetRight ? `calc((100% - ${this.insetRight}px) / 2)` : '50%';
    el.style.maxWidth = this.insetRight ? `calc(0.8 * (100vw - ${this.insetRight}px))` : '80vw';
  }

  private ensureEls(): Record<Band, HTMLDivElement> | null {
    if (typeof document === 'undefined') return null;
    // Must live inside `.player-container` (a z-index 100 stacking context): on webOS the hardware video surface erases anything below it.
    const host = document.querySelector('.player-container') ?? document.body;
    if (this.els?.bottom.isConnected) {
      for (const b of BANDS) if (this.els[b].parentElement !== host) host.appendChild(this.els[b]);
      return this.els;
    }
    const make = (band: Band) => {
      const el = document.createElement('div');
      el.id = band === 'top' ? `${this.idPrefix}-top` : this.idPrefix;
      el.style.cssText = [
        'position: absolute',
        'left: 50%',
        'transform: translateX(-50%)',
        'max-width: 80vw',
        'padding: 6px 14px',
        'background: transparent',
        'color: #fff',
        `font-size: ${domCueFontSize(this.sizeScale)}`,
        'font-weight: 500',
        'line-height: 1.3',
        'text-align: center',
        'text-shadow: 0 2px 4px rgba(0, 0, 0, 0.9)',
        'pointer-events: none',
        // Below the controls row (z-40, raised to z-55 while the sprite preview is
        // up) and above the video: at 1000 a cue covered the seek thumbnail.
        'z-index: 30',
        'white-space: pre-wrap',
        'display: none',
      ].join(';');
      this.place(el, band);
      host.appendChild(el);
      return el;
    };
    this.els = { top: make('top'), bottom: make('bottom') };
    return this.els;
  }

  private renderAll(top: string, bottom: string): void {
    if (top === this.last.top && bottom === this.last.bottom) return;
    const els = this.ensureEls();
    if (!els) return;
    for (const [band, text] of [['top', top], ['bottom', bottom]] as const) {
      this.last[band] = text;
      renderCueText(els[band], text);
      els[band].style.display = text ? 'block' : 'none';
    }
  }
}

const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', nbsp: '\u00a0', lrm: '\u200e', rlm: '\u200f' };
const decode = (t: string) => t.replace(/&(amp|lt|gt|nbsp|lrm|rlm);/g, (_, n: string) => ENTITIES[n]);
const STYLE_TOKEN = /(<\/?(?:b|i|u|br)\s*\/?>)/i;

/** Fills `el` from cue text: only b/i/u/br tokens become elements, everything else is a text node. */
export function renderCueText(el: HTMLElement, text: string): void {
  el.replaceChildren();
  const open: HTMLElement[] = [];
  const parent = () => open[open.length - 1] ?? el;
  for (const part of text.split(STYLE_TOKEN)) {
    const tag = /^<(\/?)(b|i|u|br)\s*\/?>$/i.exec(part);
    if (!tag) {
      if (part) parent().append(document.createTextNode(decode(part)));
    } else if (tag[2].toLowerCase() === 'br') {
      parent().append(document.createElement('br'));
    } else if (!tag[1]) {
      const node = document.createElement(tag[2].toLowerCase());
      parent().append(node);
      open.push(node);
    } else if (open.length && open[open.length - 1].localName === tag[2].toLowerCase()) {
      open.pop();
    }
  }
}

export function parseVtt(raw: string): VttCue[] {
  const cues: VttCue[] = [];
  const blocks = raw.replace(/\r\n/g, '\n').split('\n\n');
  for (const block of blocks) {
    const lines = block.trim().split('\n');
    const timeLine = lines.find((l) => l.includes('-->'));
    if (!timeLine) continue;
    const [startStr, endStr] = timeLine.split('-->').map((s) => s.trim());
    const start = vttTimeToSec(startStr);
    const end = vttTimeToSec(endStr);
    if (isNaN(start) || isNaN(end)) continue;
    const textLines = lines.slice(lines.indexOf(timeLine) + 1);
    // Drops non-styling tags; {@link renderCueText} never parses what is left as HTML.
    const text = textLines.join('<br>').replace(/<\/?[^>]*>/g, (tag) => {
      if (/^<\/?(b|i|u|br)\s*\/?>$/i.test(tag)) return tag;
      return '';
    });
    // Line numbers count from the top when non-negative; a percentage is a
    // share of the height, and only the upper band counts as top.
    const line = /\bline:(-?[\d.]+)(%?)/.exec(timeLine);
    const top = !!line && (line[2] ? +line[1] < 40 : +line[1] >= 0);
    if (text) cues.push({ start, end, text, top });
  }
  return cues.sort((a, b) => a.start - b.start);
}

function vttTimeToSec(ts: string): number {
  const clean = ts.split(' ')[0];
  const parts = clean.split(':');
  if (parts.length === 3) {
    return +parts[0] * 3600 + +parts[1] * 60 + parseFloat(parts[2]);
  }
  if (parts.length === 2) {
    return +parts[0] * 60 + parseFloat(parts[1]);
  }
  return NaN;
}
