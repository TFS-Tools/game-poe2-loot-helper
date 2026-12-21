/** Where the item check overlay appears and when it closes by itself (screen coordinates in DIP). */

export interface Point { x: number; y: number }
export interface Rect extends Point { width: number; height: number }

const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(v, max));

/** The game's item popup is centred on the item; half its width, as a share of the screen height. */
const POPUP_HALF = 0.27;

/** Next to the item popup, towards the middle of the screen; on the other side if there is no room. */
export function besideItem(cursor: Point, size: { width: number; height: number }, area: Rect): Point {
  const gap = Math.round(area.height * POPUP_HALF);
  const left = cursor.x - gap - size.width;
  const right = cursor.x + gap;
  const fitsLeft = left >= area.x;
  const fitsRight = right + size.width <= area.x + area.width;
  const preferLeft = cursor.x > area.x + area.width / 2;
  const x = preferLeft ? (fitsLeft || !fitsRight ? left : right) : fitsRight || !fitsLeft ? right : left;
  return {
    x: clamp(x, area.x, Math.max(area.x, area.x + area.width - size.width)),
    y: clamp(Math.round(cursor.y - size.height / 2), area.y, Math.max(area.y, area.y + area.height - size.height)),
  };
}

const ITEM_RADIUS = 70;
const TOLERANCE = 40;

const distance = (p: Point, r: Rect) =>
  Math.hypot(Math.max(r.x - p.x, 0, p.x - (r.x + r.width)), Math.max(r.y - p.y, 0, p.y - (r.y + r.height)));

/** Tells when the mouse left the item – but not while it is on its way to the overlay or on it. */
export class LeaveWatch {
  private nearest = Infinity;
  constructor(private readonly item: Point) {}

  left(cursor: Point, overlay: Rect): boolean {
    const d = distance(cursor, overlay);
    this.nearest = Math.min(this.nearest, d, distance(this.item, overlay));
    if (Math.hypot(cursor.x - this.item.x, cursor.y - this.item.y) <= ITEM_RADIUS) return false;
    return d > this.nearest + TOLERANCE;
  }
}
