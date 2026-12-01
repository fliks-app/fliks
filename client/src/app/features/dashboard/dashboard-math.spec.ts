import { describe, expect, it } from 'vitest';
import { daysToFull, reasonGroup, streamReasonGroups, usedPercent } from './dashboard-math';

describe('dashboard-math', () => {
  it('maps engine reasons to groups, unknown to other', () => {
    expect(reasonGroup('SubtitleBurnIn')).toBe('subtitles');
    expect(reasonGroup('StreamLimit')).toBe('quality_limit');
    expect(reasonGroup('VideoHdrNotSupported')).toBe('video_format');
    expect(reasonGroup('VideoCrop')).toBe('picture');
    expect(reasonGroup('AudioChannelsNotSupported')).toBe('audio');
    expect(reasonGroup('ClientRequiresHls')).toBe('container');
    expect(reasonGroup('PitchShifted')).toBe('other');
    expect(reasonGroup('SomethingNew')).toBe('other');
  });

  it('lists each group of a stream once', () => {
    expect(
      streamReasonGroups({ videoReasons: ['SubtitleBurnIn', 'VideoCodecNotSupported'], audioReasons: ['AudioCodecNotSupported', 'AudioChannelsNotSupported'], containerReasons: [] }),
    ).toEqual(['subtitles', 'video_format', 'audio']);
  });

  it('computes usage and days to full', () => {
    expect(usedPercent(25, 100)).toBe(75);
    expect(usedPercent(0, 0)).toBe(0);
    expect(daysToFull({ freeSpace: 600, totalSpace: 1000, addedBytes30d: 300 })).toBe(60);
    expect(daysToFull({ freeSpace: 600, totalSpace: 1000, addedBytes30d: 0 })).toBeNull();
  });
});
