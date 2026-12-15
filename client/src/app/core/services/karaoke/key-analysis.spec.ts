import { keyName, noteName } from './key-analysis';

const names = { major: 'C Db D Eb E F F# G Ab A Bb B'.split(' '), minor: 'Cm C#m Dm Ebm Em Fm F#m Gm G#m Am Bbm Bm'.split(' ') };

describe('key analysis', () => {
  it('names the shifted key and note', () => {
    expect(keyName({ tonic: 9, mode: 'minor' }, 2, names)).toBe('Bm');
    expect(keyName({ tonic: 0, mode: 'major' }, -1, names)).toBe('B');
    expect(noteName(60, names.major)).toBe('C4');
    expect(noteName(57.4, names.major)).toBe('A3');
    expect(noteName(60, 'Do Re Mi Fa Sol La Si'.split(' '), -1)).toBe('Do3');
  });
});
