export interface ChapterSpan {
  startSeconds: number;
  endSeconds: number;
  title?: string;
}

export interface ChapterRow {
  start: number;
  kind: 'intro' | 'outro' | 'chapter';
  title: string | null;
  /** 1-based position among the file's chapters; 0 for a marker row. */
  number: number;
}

/** A chapter starting this close to a marker is the marker's own boundary, not a separate row. */
const MARKER_MERGE_SECONDS = 1;

/** Intro and credits markers merged with the chapters, in playback order. */
export function buildChapterRows(
  chapters: readonly ChapterSpan[],
  intro: { startSeconds: number } | null,
  outro: { startSeconds: number } | null,
): ChapterRow[] {
  const markers: ChapterRow[] = [
    ...(intro ? [{ start: intro.startSeconds, kind: 'intro' as const, title: null, number: 0 }] : []),
    ...(outro ? [{ start: outro.startSeconds, kind: 'outro' as const, title: null, number: 0 }] : []),
  ];
  const rows = chapters
    .map((c, i): ChapterRow => ({ start: c.startSeconds, kind: 'chapter', title: c.title ?? null, number: i + 1 }))
    .filter((c) => !markers.some((m) => Math.abs(m.start - c.start) <= MARKER_MERGE_SECONDS));
  return [...markers, ...rows].sort((a, b) => a.start - b.start);
}

/** Index of the row the playhead is in, or -1 before the first. */
export function currentChapterRow(rows: readonly ChapterRow[], t: number): number {
  let cur = -1;
  rows.forEach((r, i) => {
    if (r.start <= t) cur = i;
  });
  return cur;
}
