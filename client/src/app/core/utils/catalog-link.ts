export interface CatalogLink {
  commands: string[];
  queryParams?: { name: string };
}

interface ExternalId {
  provider: string;
  value: string;
}

/** Catalog page of a library artist, person or author, from its external ids. */
export function catalogLink(
  kind: 'artist' | 'person' | 'author',
  externalIds: readonly ExternalId[] | null | undefined,
  name?: string,
): CatalogLink | null {
  const find = (...providers: string[]) =>
    providers.map((p) => externalIds?.find((e) => e.provider === p)).find((e) => !!e);
  if (kind === 'artist') {
    const id = find('musicbrainz');
    return id ? { commands: ['/discover/artist', id.provider, id.value] } : null;
  }
  if (kind === 'person') {
    const id = find('tmdb', 'tvdb');
    return id ? { commands: ['/discover/person', id.provider, id.value] } : null;
  }
  const id = find('openlibrary');
  return id && name ? { commands: ['/discover/person', id.provider, id.value], queryParams: { name } } : null;
}
