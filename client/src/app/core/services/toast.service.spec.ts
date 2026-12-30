import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ToastService } from './toast.service';

describe('ToastService.notify', () => {
  const base = { title: 'T', body: 'B', actions: [{ label: 'Open', run: () => {} }] };

  it('replaces the toast with the same tag', () => {
    const toast = TestBed.inject(ToastService);
    toast.notify({ ...base, tag: 'episodes:1', tv: false });
    toast.notify({ ...base, body: 'B2', tag: 'episodes:1', tv: false });
    expect(toast.toasts().map((t) => t.message)).toEqual(['B2']);
  });

  it('drops the buttons on a TV', () => {
    const toast = TestBed.inject(ToastService);
    toast.notify({ ...base, tv: true });
    expect(toast.toasts()[0].actions).toEqual([]);
  });
});

describe('ToastService repeats', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it('shows a repeated success for its full duration', () => {
    const toast = TestBed.inject(ToastService);
    toast.success('Added', 4000);
    vi.advanceTimersByTime(3000);
    toast.success('Added', 4000);
    expect(toast.toasts()).toHaveLength(1);
    vi.advanceTimersByTime(3000);
    expect(toast.toasts()).toHaveLength(1);
    vi.advanceTimersByTime(1000);
    expect(toast.toasts()).toHaveLength(0);
  });

  it('shows a success again after it was closed by hand', () => {
    const toast = TestBed.inject(ToastService);
    toast.success('Added');
    toast.close(toast.toasts()[0].id);
    toast.success('Added');
    expect(toast.toasts()).toHaveLength(1);
  });

  it('keeps an error closed by hand quiet', () => {
    const toast = TestBed.inject(ToastService);
    toast.error('Down');
    toast.close(toast.toasts()[0].id);
    toast.error('Down');
    expect(toast.toasts()).toHaveLength(0);
  });
});
