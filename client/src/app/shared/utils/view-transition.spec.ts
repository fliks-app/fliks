import {
  adoptPosterStamp,
  betweenPosterPages,
  classUntilDone,
  clearPosterStamps,
  clearStalePosterStamps,
  dashboardTrip,
  enteringPosterPage,
  hasPosterStamp,
  leavingPosterPage,
  markViewTransition,
  releasePosterStamp,
  stampPoster,
  viewTransitionDone,
  viewTransitionRunning,
} from './view-transition';

/** The stamp deliberately outlives the click that set it (the back transition
 *  reads it again), so the regressions worth guarding are both about a STALE
 *  stamp pairing the destination poster with the wrong card. */
describe('view-transition poster stamps', () => {
  function img(): HTMLImageElement {
    const el = document.createElement('img');
    document.body.appendChild(el);
    return el;
  }

  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('a rebuilt card takes over the stamp only once its stamped twin left the page', () => {
    const clicked = img();
    stampPoster(clicked, 7);
    const twin = img();

    adoptPosterStamp(twin, 'media-poster-7');
    expect(twin.style.viewTransitionName).toBe('');

    clicked.remove();
    adoptPosterStamp(img(), 'media-poster-8');
    adoptPosterStamp(twin, 'media-poster-7');
    expect(twin.style.viewTransitionName).toBe('media-poster-7');
  });

  it('releases the stamp of a reused card, not another card\'s', () => {
    const clicked = img();
    stampPoster(clicked, 7);
    releasePosterStamp(img());
    expect(clicked.style.viewTransitionName).toBe('media-poster-7');
    releasePosterStamp(clicked);
    expect(clicked.style.viewTransitionName).toBe('');
  });

  it('leaves only the newly stamped image named', () => {
    const first = img();
    const second = img();

    stampPoster(first, 7);
    expect(first.style.viewTransitionName).toBe('media-poster-7');

    stampPoster(second, 9);
    expect(second.style.viewTransitionName).toBe('media-poster-9');
    // Same media in two rows would otherwise abort the transition on a
    // duplicate name; a different media would animate from the wrong card.
    expect(first.style.viewTransitionName).toBe('');
  });

  it('lifts the clicked card\'s badges with its poster', () => {
    const card = img();
    const overlay = document.createElement('div');
    overlay.setAttribute('data-card-overlay', '');
    document.body.appendChild(overlay);

    stampPoster(card, 7, null, overlay);
    expect(overlay.style.viewTransitionName).toBe('media-card-overlay');

    // A second card must not leave two overlays named: a duplicate aborts the
    // whole transition.
    stampPoster(img(), 9);
    expect(overlay.style.viewTransitionName).toBe('');
  });

  it('names an episode target on the episode id, not the series', () => {
    const card = img();

    stampPoster(card, 5, 42);

    // The episode page's hero is the still; the series name would pair the
    // card with the poster and morph it into the wrong image.
    expect(card.style.viewTransitionName).toBe('media-poster-ep-42');
  });

  it("leaves a page's own declared name alone", () => {
    const hero = img();
    // A media page declares this through a style binding, which Angular only
    // rewrites when its value changes — so taking it away here took it away
    // for the rest of a cached page's life, and the trip back from it found
    // no partner for the card, morphing the badge overlay instead.
    hero.style.viewTransitionName = 'media-poster-7';
    const card = img();

    stampPoster(card, 9);

    expect(hero.style.viewTransitionName).toBe('media-poster-7');
    expect(card.style.viewTransitionName).toBe('media-poster-9');

    clearPosterStamps();
    expect(hero.style.viewTransitionName).toBe('media-poster-7');
    expect(card.style.viewTransitionName).toBe('');
  });

  it('keeps and clears a stamp whose page the route cache detached', () => {
    const card = img();
    stampPoster(card, 7, 125);
    card.remove();

    expect(hasPosterStamp()).toBe(true);
    clearPosterStamps();
    expect(hasPosterStamp()).toBe(false);
    expect(card.style.viewTransitionName).toBe('');
  });

  it('clears every stamp for a navigation that owns no poster', () => {
    const card = img();
    stampPoster(card, 7);

    clearPosterStamps();

    expect(card.style.viewTransitionName).toBe('');
  });

  it('keeps a class the transition arriving asked for when the one before settles', async () => {
    let settleFirst!: () => void;
    const first = { finished: new Promise<void>((resolve) => (settleFirst = resolve)) };
    const second = { finished: new Promise<void>(() => undefined) };

    classUntilDone(first, 'vt-shared');
    classUntilDone(second, 'vt-shared');
    settleFirst();
    await new Promise((resolve) => setTimeout(resolve));

    expect(document.documentElement.classList.contains('vt-shared')).toBe(true);
    document.documentElement.classList.remove('vt-shared');
  });

  describe('enteringPosterPage', () => {
    function route(path: string) {
      return { routeConfig: null, firstChild: { routeConfig: { path }, firstChild: null } };
    }

    it('marks the way back for its own animation', () => {
      expect(leavingPosterPage(route('movies/:id'), route(''))).toBe(true);
      expect(leavingPosterPage(route(''), route('movies/:id'))).toBe(false);
      // Detail to detail stays on a poster on both sides.
      expect(leavingPosterPage(route('movies/:id'), route('series/:id'))).toBe(false);
      // Opening the player is not a return to a list of cards: the hero would
      // find no partner there and animate alone over the backdrop.
      expect(leavingPosterPage(route('movies/:id'), route('watch/:mediaFileId'))).toBe(false);
    });

    it('holds on the way in and not on the way back', () => {
      // The tuned crop and easing only suit the card growing into the poster.
      expect(enteringPosterPage(route(''), route('movies/:id'))).toBe(true);
      expect(enteringPosterPage(route('movies/:id'), route(''))).toBe(false);
      // A card already on a poster page stacks a sibling: the slide owns that.
      expect(enteringPosterPage(route('movies/:id'), route('series/:id'))).toBe(false);
      // Closing the player back onto the detail page: its own shrink owns that.
      expect(enteringPosterPage(route('watch/:mediaFileId'), route('movies/:id'))).toBe(false);
    });
  });

  describe.each(['books/:id', 'comics/:id'])('%s', (path) => {
    const node = (p: string) => ({ routeConfig: null, firstChild: { routeConfig: { path: p }, firstChild: null } });

    it('morphs in from a card, out to a list and between two detail pages', () => {
      expect(enteringPosterPage(node(''), node(path))).toBe(true);
      expect(leavingPosterPage(node(path), node(''))).toBe(true);
      expect(betweenPosterPages(node(path), node('movies/:id'))).toBe(true);
      expect(enteringPosterPage(node(path), node(path))).toBe(false);
    });
  });

  describe('clearStalePosterStamps', () => {
    /** Mirrors the root snapshot the router hands the hook: its own routeConfig
     *  is null, the path sits on the leaf. */
    function route(path: string) {
      return { routeConfig: null, firstChild: { routeConfig: { path }, firstChild: null } };
    }

    it('keeps the stamp while a poster page is on either side', () => {
      const card = img();
      stampPoster(card, 7);

      clearStalePosterStamps(route(''), route('movies/:id'));
      expect(card.style.viewTransitionName).toBe('media-poster-7');

      // Back navigation: the morph reads the stamp on the re-attached card.
      clearStalePosterStamps(route('series/:id'), route(''));
      expect(card.style.viewTransitionName).toBe('media-poster-7');
    });

    it('drops the stamp when the player is on either side', () => {
      const card = img();
      stampPoster(card, 7);

      clearStalePosterStamps(route('movies/:id'), route('watch/:mediaFileId'));
      expect(card.style.viewTransitionName).toBe('');

      stampPoster(card, 7);
      clearStalePosterStamps(route('watch/:mediaFileId'), route('movies/:id'));
      expect(card.style.viewTransitionName).toBe('');
    });

    it('drops a stamp left over from an earlier detail visit', () => {
      const card = img();
      stampPoster(card, 7);

      clearStalePosterStamps(route(''), route('search'));

      expect(card.style.viewTransitionName).toBe('');
    });
  });
});

describe('dashboardTrip', () => {
  const top = (p: string) => ({ routeConfig: null, firstChild: { routeConfig: { path: p }, firstChild: null } });

  it('animates entering, leaving and switching dashboards, not moving inside one', () => {
    expect(dashboardTrip(top(''), top('admin'))).toBe('in');
    expect(dashboardTrip(top('account'), top('app-settings'))).toBe('in');
    expect(dashboardTrip(top('app-settings'), top(''))).toBe('out');
    expect(dashboardTrip(top('admin'), top('admin'))).toBeNull();
  });

  it('leaves the pages outside the main layout alone', () => {
    expect(dashboardTrip(top('watch/:mediaFileId'), top('admin'))).toBeNull();
    expect(dashboardTrip(top('account'), top('login'))).toBeNull();
  });
});

describe('markViewTransition', () => {
  it('flags the document while the transition runs and clears it after', async () => {
    let settle!: () => void;
    const finished = new Promise<void>((r) => (settle = r));

    markViewTransition({ finished });
    expect(viewTransitionRunning()).toBe(true);

    settle();
    await finished;
    await Promise.resolve();
    expect(viewTransitionRunning()).toBe(false);
  });
});

describe('viewTransitionDone', () => {
  it('resolves right away when no transition is running', async () => {
    await expect(viewTransitionDone()).resolves.toBeUndefined();
  });

  it('waits for the running transition before resolving', async () => {
    let settle!: () => void;
    const finished = new Promise<void>((r) => (settle = r));
    markViewTransition({ finished });

    let settled = false;
    void viewTransitionDone().then(() => (settled = true));
    await Promise.resolve();
    expect(settled).toBe(false);

    settle();
    await finished;
    await Promise.resolve();
    expect(settled).toBe(true);
  });
});
