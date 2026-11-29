import { spriteTile } from '../../../core/utils/player.utils';
import { buildChapterRows, currentChapterRow } from './chapter-rows';

const ch = (s: number, title?: string) => ({ startSeconds: s, endSeconds: s + 10, title });

describe('chapter rows', () => {
  it('numbers a chapter by its own index and merges one within 1 s of a marker', () => {
    const rows = buildChapterRows([ch(0), ch(60.5), ch(300)], { startSeconds: 60 }, { startSeconds: 900 });
    expect(rows.map((r) => [r.kind, r.start, r.number])).toEqual([
      ['chapter', 0, 1],
      ['intro', 60, 0],
      ['chapter', 300, 3],
      ['outro', 900, 0],
    ]);
  });

  it('finds the current row', () => {
    const rows = buildChapterRows([ch(10), ch(100)], null, null);
    expect(currentChapterRow(rows, 5)).toBe(-1);
    expect(currentChapterRow(rows, 10)).toBe(0);
    expect(currentChapterRow(rows, 500)).toBe(1);
  });
});

describe('spriteTile', () => {
  const meta = { interval: 10, columns: 3, thumbWidth: 100, thumbHeight: 50, count: 7 };

  it('floors the time to a tile and offsets by column and row', () => {
    const t = spriteTile(meta, 59.9, 0.5);
    expect(t['width']).toBe('50px');
    expect(t['background-size']).toBe('150px 75px');
    expect(t['background-position']).toBe('-100px -25px');
  });

  it('clamps past the last tile', () => {
    expect(spriteTile(meta, 9999, 1)['background-position']).toBe('0px -100px');
  });
});
