/** Lowercase, accent-free, punctuation folded to single spaces: "doigt d’honneur" and "Doigt d honneur" match. */
export function normalizeText(s: string): string {
  return s
    .normalize('NFD')
    .replace(/\p{M}+/gu, '')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();
}
