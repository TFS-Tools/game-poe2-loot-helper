import { describe, expect, it } from 'vitest';
import { besideItem, LeaveWatch } from '../src/main/overlayplace';

const area = { x: 0, y: 0, width: 1920, height: 1080 };
const size = { width: 372, height: 500 };

describe('besideItem', () => {
  it('leaves room for the item popup, towards the middle of the screen', () => {
    const right = besideItem({ x: 1600, y: 700 }, size, area);
    expect(right.x + size.width).toBeLessThanOrEqual(1600 - 250);
    expect(besideItem({ x: 300, y: 500 }, size, area).x).toBeGreaterThanOrEqual(550);
  });
  it('always stays on the screen, also on a second monitor', () => {
    for (const a of [area, { x: -1280, y: 200, width: 1280, height: 720 }, { x: 0, y: 0, width: 800, height: 600 }])
      for (const fx of [0, 0.5, 1]) for (const fy of [0, 0.5, 1]) {
        const p = besideItem({ x: a.x + a.width * fx, y: a.y + a.height * fy }, size, a);
        expect(p.x).toBeGreaterThanOrEqual(a.x);
        expect(p.x + size.width).toBeLessThanOrEqual(a.x + a.width);
        expect(p.y).toBeGreaterThanOrEqual(a.y);
        expect(p.y + size.height).toBeLessThanOrEqual(a.y + a.height);
      }
  });
});

describe('LeaveWatch', () => {
  const overlay = { x: 1000, y: 400, width: 372, height: 500 };
  const run = (...path: [number, number][]) => {
    const w = new LeaveWatch({ x: 1650, y: 700 });
    return path.map(([x, y]) => w.left({ x, y }, overlay));
  };
  it('ignores small movements on the item', () => expect(run([1650, 700], [1690, 720], [1630, 660])).toEqual([false, false, false]));
  it('closes when the mouse moves away', () => expect(run([1650, 700], [1800, 700]).at(-1)).toBe(true));
  it('closes when the mouse was already gone as the overlay appeared', () => expect(run([1900, 200])).toEqual([true]));
  it('lets the mouse reach the overlay and closes after it left', () =>
    expect(run([1650, 700], [1550, 700], [1400, 690], [1200, 600], [1390, 600], [1480, 600])).toEqual([false, false, false, false, false, true]));
});
