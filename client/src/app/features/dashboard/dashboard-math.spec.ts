import { describe, expect, it } from 'vitest';
import { daysToFull, reasonGroup, streamReasonGroups, usedPercent } from './dashboard-math';

describe('dashboard-math', () => {
  it('maps every engine reason to its group, unknown to other', () => {
    const expected: Record<string, string> = {
      SubtitleBurnIn: 'subtitles',
      VideoBitrateNotSupported: 'quality_limit', StreamLimit: 'quality_limit', VideoAbr: 'quality_limit', VideoQualityReduced: 'quality_limit',
      VideoCodecNotSupported: 'video_format', VideoCodecTagNotSupported: 'video_format', VideoProfileNotSupported: 'video_format',
      VideoLevelNotSupported: 'video_format', VideoBitDepthNotSupported: 'video_format', VideoHdrNotSupported: 'video_format',
      VideoResolutionNotSupported: 'video_format', VideoDolbyVisionP7NotSupported: 'video_format',
      VideoCrop: 'picture', VideoInterlaced: 'picture',
      AudioCodecNotSupported: 'audio', AudioChannelsNotSupported: 'audio', AudioEndsEarly: 'audio', AudioFormatMayChange: 'audio',
      AudioStartOffset: 'audio', ClientCannotSwitchAudio: 'audio',
      ContainerNotSupported: 'container', MuxNotSupported: 'container', ClientRequiresHls: 'container', ClientNeedsHlsSubtitles: 'container',
      ClientRejectedCopy: 'other', PitchShifted: 'other', SomethingNew: 'other',
    };
    for (const [reason, group] of Object.entries(expected)) expect(reasonGroup(reason), reason).toBe(group);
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
