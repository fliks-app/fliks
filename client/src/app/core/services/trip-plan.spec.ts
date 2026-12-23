import { planTrip, type TripCandidate } from './trip-plan';

const c = (id: number, mediaId: number, minutes: number, more: Partial<TripCandidate> = {}): TripCandidate => ({
  mediaFileId: id,
  mediaId,
  episodeId: id,
  title: `t${id}`,
  posterUrl: null,
  type: 'series',
  secondsLeft: minutes * 60,
  onDevice: false,
  ...more,
});
const ids = (plan: ReturnType<typeof planTrip>) => plan.picks.map((p) => p.mediaFileId);
const one = () => 1;

describe('planTrip', () => {
  const film = c(1, 1, 40);
  const a = [c(20, 2, 30), c(21, 2, 30), c(22, 2, 30)];
  const b = [c(30, 3, 30), c(31, 3, 30)];

  it('takes started titles first, then the series in turn', () => {
    expect(ids(planTrip([film], [a, b], 600 * 60, one, Infinity))).toEqual([1, 20, 30, 21, 31, 22]);
  });
  it('stops once the time is filled, the last title included', () => {
    const plan = planTrip([film], [a, b], 60 * 60, one, Infinity);
    expect(ids(plan)).toEqual([1, 20]);
    expect(plan.seconds).toBe(70 * 60);
  });
  it('lists a started episode once', () => {
    expect(ids(planTrip([a[0]], [a], 60 * 60, one, Infinity))).toEqual([20, 21]);
  });
  it('never takes two versions of one title', () => {
    const other = c(99, 2, 30, { episodeId: 20 });
    expect(ids(planTrip([other], [a], 60 * 60, one, Infinity))).toEqual([99, 21]);
  });
  it('counts what is on the device without listing it', () => {
    const plan = planTrip([c(1, 1, 40, { onDevice: true })], [a], 60 * 60, one, Infinity);
    expect(ids(plan)).toEqual([20]);
    expect(plan.seconds).toBe(70 * 60);
  });
  it('counts the time already on the device apart', () => {
    const plan = planTrip([c(1, 1, 40, { onDevice: true })], [a], 60 * 60, one, Infinity);
    expect(plan.onDeviceSeconds).toBe(40 * 60);
  });
  it('skips a film too large and goes on', () => {
    const plan = planTrip([film], [a], 60 * 60, (id) => (id === 1 ? 10 : 1), 5);
    expect(ids(plan)).toEqual([20, 21]);
    expect(plan.full).toBe(true);
  });
  it('ends a series at its first episode that does not fit, not the others', () => {
    const plan = planTrip([film], [a, b], 600 * 60, (id) => (id === 21 ? 10 : 1), 9);
    expect(ids(plan)).toEqual([1, 20, 30, 31]);
    expect(plan.full).toBe(true);
  });
  it('lists a file without a size estimate, without one', () => {
    const plan = planTrip([film], [], 60 * 60, () => 'unknown', 0);
    expect(plan.picks[0].bytes).toBeNull();
  });
  it('passes over a file with nothing to download, and a title with nothing left', () => {
    const plan = planTrip([c(5, 5, 0), film], [a], 30 * 60, (id) => (id === 1 ? 'unavailable' : 1), Infinity);
    expect(ids(plan)).toEqual([20]);
    expect(plan.full).toBe(false);
  });
});
