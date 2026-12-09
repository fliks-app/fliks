let markHidden!: () => void;

/** Resolves once the native splash has been hidden. */
export const splashHidden = new Promise<void>((resolve) => (markHidden = resolve));

export async function hideSplash(hide: () => Promise<void>): Promise<void> {
  try {
    await hide();
  } finally {
    markHidden();
  }
}
