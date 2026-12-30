import { describe, expect, it } from 'vitest';
import { newYearPhase } from './NewYearEffects';

describe('New Year phase', () => {
  it('shows ambient decorations only on December 31 and January 1', () => {
    expect(newYearPhase(new Date(2026, 11, 30, 23, 59), true, null)).toEqual({ ambient: false, celebrate: false, year: 2026 });
    expect(newYearPhase(new Date(2026, 11, 31, 12, 0), true, null)).toEqual({ ambient: true, celebrate: false, year: 2026 });
    expect(newYearPhase(new Date(2027, 0, 1, 0, 0), true, 2026)).toEqual({ ambient: true, celebrate: true, year: 2027 });
    expect(newYearPhase(new Date(2027, 0, 2, 0, 0), true, 2027)).toEqual({ ambient: true, celebrate: false, year: 2027 });
    expect(newYearPhase(new Date(2027, 0, 3, 23, 59), true, 2027)).toEqual({ ambient: true, celebrate: false, year: 2027 });
    expect(newYearPhase(new Date(2027, 0, 4, 0, 0), true, 2027)).toEqual({ ambient: false, celebrate: false, year: 2027 });
  });

  it('shows the fireworks greeting once per year and respects the toggle', () => {
    const newYearsDay = new Date(2027, 0, 1, 9, 30);
    expect(newYearPhase(newYearsDay, true, null).celebrate).toBe(true);
    expect(newYearPhase(newYearsDay, true, 2027).celebrate).toBe(false);
    expect(newYearPhase(newYearsDay, false, null)).toEqual({ ambient: false, celebrate: false, year: 2027 });
    expect(newYearPhase(new Date(2026, 11, 31, 23, 59), false, null).ambient).toBe(false);
  });
});
