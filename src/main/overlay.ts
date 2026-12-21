import { BrowserWindow, screen } from 'electron';
import { join } from 'node:path';
import type { OverlayContent } from '../shared/types';
import { focusWindowByTitle, foregroundWindowTitle } from '@poe2/core/win32';
import { log } from './log';
import { besideItem, LeaveWatch } from './overlayplace';

/**
 * Item check overlay, built like the Price Check overlay: a frameless window above the game that
 * appears without taking the focus and can be dragged from anywhere. It appears beside the item and
 * closes when the mouse leaves; or, if the player prefers, stays open until closed (× or Esc) and
 * remembers where it was left. No automatic actions in the game.
 */

const WIDTH = 380;
const alive = (w: BrowserWindow | null): w is BrowserWindow => !!w && !w.isDestroyed();

export interface OverlayOptions {
  gameTitle: string;
  getPosition: () => { x: number; y: number } | undefined;
  savePosition: (p: { x: number; y: number }) => void;
  /** true = stays open at its saved place, false = beside the item until the mouse leaves. */
  stays: () => boolean;
}

export class Overlay {
  private win: BrowserWindow | null = null;
  private placing = false;
  private drag: { cursor: Electron.Point; bounds: Electron.Rectangle } | null = null;
  private cursorAtCheck = { x: 0, y: 0 };
  private watch: NodeJS.Timeout | null = null;
  private leave: NodeJS.Timeout | null = null;
  /** Wanted on screen (it becomes visible once its size is known). */
  private open = false;
  private fresh = false;
  private gameWasFront = true;
  private quitting = false;

  constructor(private readonly opts: OverlayOptions) {}

  create() {
    const win = new BrowserWindow({
      width: WIDTH,
      height: 200,
      show: false,
      frame: false,
      transparent: true,
      resizable: false,
      skipTaskbar: true,
      // Focusable so clicks reliably reach it over a fullscreen game; it appears without the focus.
      focusable: true,
      alwaysOnTop: true,
      webPreferences: { preload: join(__dirname, 'preload.js'), backgroundThrottling: false },
    });
    this.win = win;
    win.setAlwaysOnTop(true, 'screen-saver');
    void win.loadFile(join(__dirname, 'overlay.html'));
    win.on('moved', () => {
      if (!alive(win) || this.placing || this.drag || !this.opts.stays()) return;
      const { x, y } = win.getBounds();
      this.opts.savePosition({ x, y });
    });
    // A crashed or hanging overlay must never leave an invisible window above the game.
    const recover = (why: string) => {
      log(`overlay ${why} – recreating`);
      if (this.quitting) return;
      if (alive(win)) win.destroy();
      if (this.win === win) this.create();
    };
    win.webContents.on('render-process-gone', (_e, d) => recover(`crashed (${d.reason})`));
    win.on('unresponsive', () => recover('not responding'));
  }

  get webContents() {
    return alive(this.win) ? this.win.webContents : null;
  }

  isOwnWindow(handle: bigint): boolean {
    return alive(this.win) && this.win.getNativeWindowHandle().readBigUInt64LE(0) === handle;
  }

  /** Remembers where the item is: called when the hotkey is pressed, before anything is calculated. */
  markItem() {
    this.cursorAtCheck = screen.getCursorScreenPoint();
  }

  /** Sends new content; the overlay is placed once it reports its size. */
  show(content: OverlayContent) {
    if (!alive(this.win)) return;
    this.open = this.fresh = true;
    this.stopLeaveWatch();
    this.win.webContents.send('overlay:content', content);
  }

  /** More content for the item already shown; false if the overlay was closed in the meantime. */
  update(content: OverlayContent): boolean {
    if (!alive(this.win) || !this.open) return false;
    this.win.webContents.send('overlay:content', content);
    return true;
  }

  /** Called with the rendered size of the content. */
  place(size: { width: number; height: number }) {
    const win = this.win;
    if (!alive(win) || !this.open) return;
    const width = Math.max(120, Math.ceil(Number(size.width) || WIDTH));
    const rawHeight = Math.ceil(Number(size.height) || 200);
    const origin = this.origin(width, rawHeight);
    const area = screen.getDisplayNearestPoint(origin).workArea;
    const height = Math.max(60, Math.min(rawHeight, area.height));
    const y = Math.max(area.y, Math.min(origin.y, area.y + area.height - height));
    this.placing = true;
    try {
      win.setBounds({ x: Math.round(origin.x), y: Math.round(y), width, height });
    } finally {
      setTimeout(() => (this.placing = false), 50);
    }
    if (!win.isVisible()) win.showInactive(); // the game keeps the focus
    win.setAlwaysOnTop(true, 'screen-saver');
    win.moveTop();
    this.fresh = false;
    this.startWatch();
    if (!this.opts.stays() && !this.leave) this.startLeaveWatch();
  }

  /** Open overlay stays where it is; otherwise the saved position; otherwise next to the cursor. */
  private origin(width: number, height: number) {
    if (alive(this.win) && this.win.isVisible() && (this.opts.stays() || !this.fresh)) {
      const b = this.win.getBounds();
      return { x: b.x, y: b.y };
    }
    if (!this.opts.stays()) return besideItem(this.cursorAtCheck, { width, height }, screen.getDisplayNearestPoint(this.cursorAtCheck).workArea);
    const saved = this.opts.getPosition();
    if (saved) {
      const area = screen.getDisplayNearestPoint(saved).workArea;
      const onScreen = saved.x >= area.x - 50 && saved.x < area.x + area.width - 50 && saved.y >= area.y - 10 && saved.y < area.y + area.height - 50;
      if (onScreen) return saved;
    }
    const c = this.cursorAtCheck;
    const area = screen.getDisplayNearestPoint(c).workArea;
    return {
      x: Math.min(Math.max(c.x + 18, area.x), area.x + area.width - width),
      y: Math.min(Math.max(c.y - 40, area.y), area.y + area.height - height),
    };
  }

  hide() {
    if (!alive(this.win)) return;
    this.open = false;
    this.endDrag();
    this.stopWatch();
    this.stopLeaveWatch();
    this.returnFocus('overlay closed');
    this.win.hide();
  }

  focus() {
    if (alive(this.win)) this.win.focus();
  }

  /** Gives the keyboard back to the game if the overlay took it (after a click into it). */
  returnFocus(reason: string) {
    if (!alive(this.win) || !this.win.isFocused()) return;
    const ok = focusWindowByTitle(this.opts.gameTitle);
    log(`focus back to the game (${reason})${ok ? '' : ' – failed'}`);
  }

  // ---------- Dragging (the renderer reports start/move/end, the window follows the cursor) ----------

  startDrag() {
    if (!alive(this.win)) return;
    this.drag = { cursor: screen.getCursorScreenPoint(), bounds: this.win.getBounds() };
  }

  moveDrag() {
    if (!this.drag || !alive(this.win)) return;
    const p = screen.getCursorScreenPoint();
    this.placing = true;
    this.win.setPosition(this.drag.bounds.x + p.x - this.drag.cursor.x, this.drag.bounds.y + p.y - this.drag.cursor.y);
    this.placing = false;
  }

  endDrag() {
    if (!this.drag) return;
    this.drag = null;
    if (!alive(this.win) || !this.opts.stays()) return;
    const { x, y } = this.win.getBounds();
    this.opts.savePosition({ x, y });
  }

  // ---------- Close when the mouse leaves the item (only the cursor position is read) ----------

  private startLeaveWatch() {
    const watch = new LeaveWatch(this.cursorAtCheck);
    this.leave = setInterval(() => {
      if (!alive(this.win) || this.drag) return;
      if (watch.left(screen.getCursorScreenPoint(), this.win.getBounds())) this.hide();
    }, 80);
  }

  private stopLeaveWatch() {
    if (this.leave) clearInterval(this.leave);
    this.leave = null;
  }

  // ---------- Stay on top after Alt+Tab ----------
  // Windows sometimes drops "always on top" when switching; when the game comes back to the front,
  // raise the overlay again. One window-title check per second – no input to the game.

  private startWatch() {
    if (this.watch) return;
    this.gameWasFront = foregroundWindowTitle() === this.opts.gameTitle;
    this.watch = setInterval(() => {
      if (!alive(this.win) || !this.win.isVisible()) return this.stopWatch();
      const gameNow = foregroundWindowTitle() === this.opts.gameTitle;
      if (gameNow && !this.gameWasFront && !this.drag) {
        this.win.setAlwaysOnTop(false);
        this.win.setAlwaysOnTop(true, 'screen-saver');
        this.win.moveTop();
      }
      this.gameWasFront = gameNow;
    }, 1000);
  }

  private stopWatch() {
    if (this.watch) clearInterval(this.watch);
    this.watch = null;
  }

  destroy() {
    this.quitting = true;
    this.stopWatch();
    this.stopLeaveWatch();
    if (alive(this.win)) this.win.destroy();
  }
}
