import type { StructuredLyrics } from '../api/lyrics.models';

/** One palette for lyrics and the pitch lane; the mark says it without colour. */
export const GOLD = '#facc15';
export const SINGER_COLOURS = ['#22c55e', '#38bdf8', '#f472b6', '#a78bfa'];
export const SINGER_MARKS = ['●', '▲', '■', '◆'];

export interface SingerStyle {
  /** 1-based singer number, 0 for a line sung by everyone. */
  n: number;
  /** Null for a group line: it keeps the main text colour. */
  colour: string | null;
  mark: string;
  /** Lane bar: singer 1 filled, others outlined, group hatched. */
  shape: 'filled' | 'outlined' | 'both';
  name?: string;
}

/** Agents that sing: a duet has two or more of them, a background or group agent never takes a side. */
export function sides(doc: StructuredLyrics): string[] {
  return (doc.agents ?? []).filter((a) => a.role === 'main' || a.role === 'voice').map((a) => a.id);
}

/** Style of a line's agent; null on a solo song, an untagged line or a background line. */
export function singerStyle(doc: StructuredLyrics, agentId?: string): SingerStyle | null {
  const agents = sides(doc);
  if (agents.length < 2) return null;
  // Nobody tagged the line: no claim here.
  if (!agentId) return null;
  const id = agentId;
  if (doc.agents?.find((a) => a.id === id)?.role === 'group') {
    return { n: 0, colour: null, mark: SINGER_MARKS[0] + SINGER_MARKS[1], shape: 'both' };
  }
  const i = agents.indexOf(id);
  if (i < 0) return null;
  return {
    n: i + 1,
    colour: SINGER_COLOURS[i % SINGER_COLOURS.length],
    mark: SINGER_MARKS[i % SINGER_MARKS.length],
    shape: i === 0 ? 'filled' : 'outlined',
    name: doc.agents?.find((a) => a.id === id)?.name,
  };
}
