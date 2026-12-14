import type { LibraryFolderChoice } from '../../../core/services/api/libraries-api.service';

/** A choice, with the free space only a manager screen knows. */
export type LibraryFolderOption = LibraryFolderChoice & { freeSpace?: number | null };

/** Folder of the chosen library: absent when there is nothing to choose, the first one being the library's default. */
export const defaultFolderId = (folders: LibraryFolderOption[] | undefined): number | null =>
  folders && folders.length > 1 ? folders[0].id : null;
