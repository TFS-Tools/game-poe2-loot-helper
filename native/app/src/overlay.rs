//! The item check window above the game, and the hotkey. Both live on one thread with its own Windows messages.
//!
//! The window never takes the keyboard from the game, also not when it is clicked: the game would miss that the
//! hotkey is released, and keep its item card open. It is one picture with transparency, so nothing invisible
//! lies above the game, and it needs no graphics context.
use crate::{
    card,
    core::{log, Content, Core},
    hotkey,
    lines::{card_lines, property_lines},
    place::{beside_item, on_screen, LeaveWatch, Rect, ITEM_RADIUS},
    raster::Raster,
    theme::Theme,
    win,
};
use eframe::egui::{self, pos2, vec2, Event, Modifiers, PointerButton, RawInput};
use engine::store::Position;
use pictures::{Finder, Small};
use std::{
    cell::RefCell,
    ptr::null_mut,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey, TME_LEAVE, TRACKMOUSEEVENT},
        WindowsAndMessaging::*,
    },
};

const WM_WAKE: u32 = WM_APP + 1;
const HOTKEY: i32 = 1;
const LEAVE_TIMER: usize = 1;
const TOP_TIMER: usize = 2;
const CARD_TIMER: usize = 3;
const DRAG_FROM: f32 = 4.0;

enum Order {
    Show(Content),
    Update(Content),
    Register(String, mpsc::Sender<bool>),
    Hide,
    Quit,
}

pub struct Handle {
    orders: mpsc::Sender<Order>,
    thread: u32,
    open: Arc<Mutex<bool>>,
}

impl Handle {
    fn send(&self, order: Order) {
        let _ = self.orders.send(order);
        unsafe { PostThreadMessageW(self.thread, WM_WAKE, 0, 0) };
    }
    pub fn show(&self, content: Content) {
        *self.open.lock().unwrap() = true;
        self.send(Order::Show(content));
    }
    /// More content for the item already shown; false if the overlay was closed in the meantime.
    pub fn update(&self, content: Content) -> bool {
        let open = *self.open.lock().unwrap();
        if open {
            self.send(Order::Update(content));
        }
        open
    }
    pub fn hide(&self) {
        self.send(Order::Hide);
    }
    /// Makes this the hotkey; false if another program uses it.
    pub fn register(&self, keys: &str) -> bool {
        let (tx, rx) = mpsc::channel();
        self.send(Order::Register(keys.into(), tx));
        rx.recv().unwrap_or(false)
    }
    pub fn quit(&self) {
        self.send(Order::Quit);
    }
}

/// A mouse button held on the card.
struct Press {
    mouse: (f32, f32),
    window: (f32, f32),
    dragging: bool,
}

/// How long to wait for the game's item card.
const SEARCH: Duration = Duration::from_millis(700);

/// The game's item card, in pixels of the screen.
#[derive(Clone, Debug, PartialEq)]
struct GameCard {
    rect: Rect,
    rows: Vec<Option<f32>>,
    properties: Vec<Option<f32>>,
    bars: Vec<f32>,
    row: f32,
    /// Lower edge of the title bar.
    head: f32,
    short: bool,
}

impl GameCard {
    fn close_to(&self, o: &GameCard) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 3.0;
        let (a, b) = (self.rect, o.rect);
        let rows = self.rows.iter().chain(&self.properties).zip(o.rows.iter().chain(&o.properties)).all(|(a, b)| match (a, b) {
            (Some(a), Some(b)) => near(*a, *b),
            _ => a.is_some() == b.is_some(),
        }) && self.bars.len() == o.bars.len();
        near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h) && rows && self.short == o.short
    }
}

/// The look of the game's item cards, once it has been read from the game files.
struct GameLook {
    finder: Finder,
    art: card::Art,
}

struct Overlay {
    core: Arc<Core>,
    window: HWND,
    open: Arc<Mutex<bool>>,
    content: Option<Content>,
    ctx: egui::Context,
    raster: Raster,
    theme: Option<Theme>,
    look: Option<GameLook>,
    /// Mouse and wheel since the last picture.
    events: Vec<Event>,
    /// The window: around all boxes.
    rect: Rect,
    /// The boxes, on the screen.
    parts: Vec<Rect>,
    /// The game's picture on the screen.
    area: Rect,
    /// Pixels per point.
    scale: f32,
    card: Option<GameCard>,
    /// The part of the screen with the card when it was found.
    card_picture: Vec<u8>,
    /// Look for the card so many more times.
    look_again: u32,
    /// Since when the card of a new item is looked for.
    search: Option<Instant>,
    ticks: u32,
    alt: bool,
    wide_height: f32,
    /// How far the user has dragged the boxes.
    shift: (f32, f32),
    /// Clicks go to the game: the mouse is still on the item, which a box may cover.
    through: bool,
    /// Where the mouse was when the hotkey was pressed.
    item: (f32, f32),
    fresh: bool,
    visible: bool,
    leave: Vec<LeaveWatch>,
    press: Option<Press>,
    on_control: bool,
    hovering: bool,
    /// Last place of the mouse in the window. Windows also reports a "move" when only the window changed.
    mouse: Option<(f32, f32)>,
    game_was_front: bool,
    dirty: bool,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

pub fn start(core: Arc<Core>) -> Handle {
    let (orders, inbox) = mpsc::channel();
    let (ready, started) = mpsc::channel();
    let open = Arc::new(Mutex::new(false));
    let shared = open.clone();
    thread::Builder::new()
        .name("overlay".into())
        .spawn(move || unsafe {
            // Creates the thread's message queue before anyone sends to it.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            let window = create_window();
            OVERLAY.set(Some(Overlay::new(core, window, shared)));
            let _ = ready.send(GetCurrentThreadId());
            run(inbox);
            OVERLAY.set(None);
            DestroyWindow(window);
        })
        .expect("overlay thread");
    Handle { orders, thread: started.recv().unwrap_or(0), open }
}

unsafe fn create_window() -> HWND {
    let class = win::wide("PoE2LootHelperOverlay");
    let instance = GetModuleHandleW(null_mut());
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(on_message);
    wc.hInstance = instance;
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    RegisterClassW(&wc);
    let title = win::wide("PoE2 Loot Helper – item check");
    CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), instance, null_mut())
}

unsafe fn run(inbox: mpsc::Receiver<Order>) {
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == WM_HOTKEY {
            with(|o| {
                o.item = win::item_place();
                o.core.item_check(None);
            });
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
        while let Ok(order) = inbox.try_recv() {
            if matches!(order, Order::Quit) {
                UnregisterHotKey(null_mut(), HOTKEY);
                return;
            }
            with(|o| o.obey(order));
        }
        // Draw once after all waiting messages.
        let mut next: MSG = std::mem::zeroed();
        if PeekMessageW(&mut next, null_mut(), 0, 0, PM_NOREMOVE) == 0 {
            with(Overlay::draw_if_needed);
        }
    }
}

/// Windows can call `on_message` while the overlay is already busy (e.g. while it moves): then the call is skipped.
fn with<T>(f: impl FnOnce(&mut Overlay) -> T) -> Option<T> {
    OVERLAY.with(|o| o.try_borrow_mut().ok()?.as_mut().map(f))
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let point = || ((l & 0xffff) as i16 as f32, ((l >> 16) & 0xffff) as i16 as f32);
    match message {
        WM_LBUTTONDOWN => {
            SetCapture(window);
            with(|o| o.pressed(point()));
        }
        WM_MOUSEMOVE => {
            with(|o| o.moved(point()));
        }
        WM_LBUTTONUP => {
            with(|o| o.released(point()));
            ReleaseCapture();
        }
        WM_CAPTURECHANGED => {
            with(|o| o.press = None);
        }
        WM_MOUSELEAVE => {
            with(Overlay::mouse_left);
        }
        WM_MOUSEWHEEL => {
            with(|o| {
                let lines = ((w >> 16) & 0xffff) as i16 as f32 / 120.0;
                o.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, lines * 3.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
                o.dirty = true;
            });
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_TIMER => {
            with(|o| match w {
                LEAVE_TIMER => o.watch_mouse(),
                CARD_TIMER => o.follow_card(),
                _ => o.stay_on_top(),
            });
        }
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

impl Overlay {
    fn new(core: Arc<Core>, window: HWND, open: Arc<Mutex<bool>>) -> Self {
        Overlay {
            core,
            window,
            open,
            content: None,
            ctx: egui::Context::default(),
            raster: Raster::default(),
            theme: None,
            look: None,
            events: Vec::new(),
            rect: Rect::default(),
            parts: Vec::new(),
            area: Rect::default(),
            scale: 1.0,
            card: None,
            card_picture: Vec::new(),
            look_again: 0,
            search: None,
            ticks: 0,
            alt: false,
            wide_height: 300.0,
            shift: (0.0, 0.0),
            through: false,
            item: win::cursor(),
            fresh: false,
            visible: false,
            leave: Vec::new(),
            press: None,
            on_control: false,
            hovering: false,
            mouse: None,
            game_was_front: true,
            dirty: false,
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Show(c) => {
                self.content = Some(c);
                self.leave.clear();
                self.search = None;
                if self.visible {
                    // The boxes of the last item could cover the card of this one.
                    self.visible = false;
                    unsafe { ShowWindow(self.window, SW_HIDE) };
                    std::thread::sleep(Duration::from_millis(50));
                }
                (self.fresh, self.dirty) = (true, true);
            }
            Order::Update(c) => {
                self.content = Some(c);
                self.dirty = true;
            }
            Order::Register(keys, reply) => unsafe {
                UnregisterHotKey(null_mut(), HOTKEY);
                let ok = hotkey::codes(&keys).is_some_and(|(m, k)| RegisterHotKey(null_mut(), HOTKEY, m, k) != 0);
                if !ok {
                    log(&format!("hotkey {keys} could not be registered"));
                }
                let _ = reply.send(ok);
            },
            Order::Hide => self.hide(),
            Order::Quit => {}
        }
    }

    fn stays(&self) -> bool {
        // Tests look at the overlay while the real mouse is somewhere else.
        self.core.state().stored.settings.overlay_stays || std::env::var_os("LOOT_HELPER_TEST").is_some()
    }

    // ---------- The game's item card ----------

    /// Looks for the card on the screen; true if it is there.
    fn find_card(&mut self) -> bool {
        let (Some(look), Some((text, rarity))) = (&self.look, self.content.as_ref().and_then(Content::item)) else { return false };
        let a = self.area;
        let height = pictures::SMALL_HEIGHT;
        let unit = a.h / height as f32;
        let width = (a.w / unit).round() as usize;
        let Some(mut pixels) = win::small_picture([a.x, a.y, a.w, a.h], width, height) else { return false };
        // Our own boxes are not a card of the game.
        for p in self.parts.iter().filter(|_| self.visible) {
            let at = |v: f32, max: usize| (v / unit).round().clamp(0.0, max as f32) as usize;
            let (x0, x1) = (at(p.x - a.x, width), at(p.x + p.w - a.x, width));
            for y in at(p.y - a.y, height)..at(p.y + p.h - a.y, height) {
                pixels[y * width + x0..y * width + x1].fill(0);
            }
        }
        let small = Small { width, height, pixels };
        if let Some(c) = &self.card {
            // Nothing new where the card is: no search.
            let now = part_of(&small, c, a, unit);
            let difference: u64 = now.iter().zip(&self.card_picture).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
            if now.len() == self.card_picture.len() && difference < now.len() as u64 * 5 {
                return true;
            }
        }
        let lines = card_lines(text);
        let mouse = ((self.item.0 - a.x) / unit, (self.item.1 - a.y) / unit);
        let found = look.finder.find(&small, rarity, mouse, &lines, &property_lines(text));
        // A frame without the text can be another card: it counts only if the right one does not appear in time.
        let late = self.fresh && self.search.is_some_and(|s| s.elapsed() >= SEARCH);
        let usable = found.as_ref().is_some_and(|f| f.sure() || late && f.likely());
        if self.fresh && (usable || late) {
            let since = self.search.map_or(0, |s| s.elapsed().as_millis());
            match &found {
                Some(f) => log(&format!("item card {} after {since} ms: title {:.2} of 2, text {:.2} of 1, {} of {} lines", if usable { "found" } else { "not found" }, f.title, f.text, f.rows.iter().flatten().count(), f.rows.len())),
                None => log(&format!("item card not found after {since} ms: no title bar at {:.0}, {:.0} of {width} x {height}", mouse.0, mouse.1)),
            }
        }
        let Some(found) = found.filter(|_| usable) else { return false };
        let k = a.h / 2160.0;
        let card = GameCard {
            rect: Rect { x: a.x + found.left * k, y: a.y + found.top * k, w: (found.right - found.left) * k, h: (found.bottom - found.top) * k },
            rows: found.rows.iter().map(|y| y.map(|y| a.y + y * k)).collect(),
            properties: found.properties.iter().map(|y| y.map(|y| a.y + y * k)).collect(),
            bars: found.bars.iter().map(|y| a.y + y * k).collect(),
            row: found.row * k,
            head: a.y + found.head * k,
            short: found.short,
        };
        self.card_picture = part_of(&small, &card, a, unit);
        if !self.card.as_ref().is_some_and(|c| c.close_to(&card)) {
            self.card = Some(card);
            self.dirty = true;
        }
        true
    }

    /// The card changes its size when Alt is pressed or released: the boxes follow it.
    fn follow_card(&mut self) {
        if self.fresh {
            self.dirty = true; // still not shown
            return;
        }
        if self.press.is_some() || self.shift != (0.0, 0.0) {
            return;
        }
        self.ticks += 1;
        let alt = win::alt_down();
        if alt != self.alt {
            self.alt = alt;
            self.look_again = 3;
        } else if self.ticks.is_multiple_of(8) {
            self.look_again = 1;
        }
        if self.look_again > 0 {
            self.look_again -= 1;
            self.find_card();
        }
    }

    // ---------- Drawing ----------

    fn draw_if_needed(&mut self) {
        if !std::mem::take(&mut self.dirty) || !*self.open.lock().unwrap() {
            return;
        }
        let Some(content) = self.content.clone() else { return };
        let state = self.core.state();
        let game = self.core.look.get().and_then(Option::as_ref);
        let new_look = self.look.is_none() && game.is_some();
        if self.theme.as_ref() != Some(&state.theme) || new_look {
            state.theme.apply(&self.ctx);
            self.ctx.set_fonts(state.theme.fonts(game.map(|g| g.font.as_slice())));
            self.theme = Some(state.theme.clone());
        }
        if let (true, Some(g)) = (new_look, game) {
            self.look = Some(GameLook { finder: Finder::new(g), art: card::Art::new(&self.ctx, g) });
        }
        let stays = self.stays();
        if self.fresh {
            let [x, y, w, h] = win::game_area(self.item);
            self.area = Rect { x, y, w, h };
            (self.card, self.shift, self.look_again, self.alt) = (None, (0.0, 0.0), 4, win::alt_down());
            // The game may show its card a moment later.
            let last = self.search.get_or_insert_with(Instant::now).elapsed() >= SEARCH;
            let found = self.find_card();
            self.dirty = false;
            if !found && !last && self.look.is_some() && content.item().is_some() {
                unsafe { SetTimer(self.window, CARD_TIMER, 60, None) };
                return;
            }
        }
        let area = self.area;
        self.scale = (area.h / 1080.0).max(0.7) * state.theme.overlay_size;
        let k = self.scale;
        let spot = match &self.card {
            Some(c) => card::Spot::Card(card::Card {
                rect: egui::Rect::from_min_size(pos2((c.rect.x - area.x) / k, (c.rect.y - area.y) / k), vec2(c.rect.w / k, c.rect.h / k)),
                rows: c.rows.iter().map(|y| y.map(|y| (y - area.y) / k)).collect(),
                properties: c.properties.iter().map(|y| y.map(|y| (y - area.y) / k)).collect(),
                bars: c.bars.iter().map(|y| (y - area.y) / k).collect(),
                row: c.row / k,
                head: (c.head - area.y) / k,
                gone: content.needs_mouse() && self.visible && !self.through,
            }),
            None => {
                let saved = state.stored.settings.overlay_position.filter(|_| stays).map(|p| (p.x as f32, p.y as f32));
                let size = (card::WIDTH * k, self.wide_height * k);
                let at = saved.map_or_else(|| beside_item(self.item, size, area), |p| on_screen(p, size, area));
                card::Spot::Free(pos2((at.0 - area.x) / k, (at.1 - area.y) / k))
            }
        };
        let art = self.look.as_ref().map(|l| &l.art);
        let events = std::mem::take(&mut self.events);
        let picture = render(&self.ctx, &mut self.raster, &content, &state.theme, art, &spot, k, (area.w, area.h), &mut self.wide_height, events);
        let from = (area.x + self.shift.0, area.y + self.shift.1);
        self.rect = Rect { x: from.0 + picture.x, y: from.1 + picture.y, w: picture.width as f32, h: picture.height as f32 };
        self.parts = picture.parts.iter().map(|p| Rect { x: p.x + from.0, y: p.y + from.1, ..*p }).collect();
        self.present(&picture);
        self.on_control = picture.on_control;
        if self.fresh || self.leave.len() != self.parts.len() {
            self.fresh = false;
            let scale = win::screen_at(self.item.0, self.item.1).1;
            self.leave = if stays { Vec::new() } else { self.parts.iter().map(|_| LeaveWatch::new(self.item, scale)).collect() };
        }
        unsafe {
            if !self.visible {
                self.visible = true;
                self.game_was_front = win::game_in_front();
                self.set_through(true);
                ShowWindow(self.window, SW_SHOWNOACTIVATE); // the game keeps the keyboard
                SetTimer(self.window, LEAVE_TIMER, 80, None);
                SetTimer(self.window, TOP_TIMER, 1000, None);
                SetTimer(self.window, CARD_TIMER, 120, None);
                self.raise();
            }
        }
        self.dirty |= picture.again;
        if self.dirty {
            unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_WAKE, 0, 0) };
        }
        for a in picture.actions {
            self.act(a);
        }
    }

    /// While the mouse is on the item, a box above it must not take the mouse from the game.
    fn set_through(&mut self, on: bool) {
        let on = on && std::env::var_os("LOOT_HELPER_TEST").is_none();
        if self.through != on {
            self.through = on;
            self.dirty |= self.content.as_ref().is_some_and(Content::needs_mouse);
            unsafe {
                let style = GetWindowLongPtrW(self.window, GWL_EXSTYLE);
                let flag = WS_EX_TRANSPARENT as isize;
                SetWindowLongPtrW(self.window, GWL_EXSTYLE, if on { style | flag } else { style & !flag });
            }
        }
    }

    fn act(&mut self, action: card::Action) {
        match action {
            card::Action::Close => self.hide(),
            card::Action::Pick(slot) => self.core.pick_slot(&slot),
            card::Action::Equip(slot) => self.core.equip(&slot),
            card::Action::Search(slot) => self.core.weighted_search(&slot),
            card::Action::OpenApp => win::show_window(win::find_window(crate::TITLE)),
        }
    }

    /// Gives Windows the new picture together with the place of the window.
    fn present(&self, p: &Picture) {
        unsafe {
            let screen = GetDC(null_mut());
            let memory = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: p.width as i32,
                biHeight: -(p.height as i32), // first row at the top
                biPlanes: 1,
                biBitCount: 32,
                ..std::mem::zeroed()
            };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bitmap.is_null() && !bits.is_null() {
                std::ptr::copy_nonoverlapping(p.bgra.as_ptr(), bits as *mut u8, p.bgra.len());
                let old = SelectObject(memory, bitmap);
                let at = POINT { x: self.rect.x as i32, y: self.rect.y as i32 };
                let size = SIZE { cx: p.width as i32, cy: p.height as i32 };
                let zero = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                if UpdateLayeredWindow(self.window, screen, &at, &size, memory, &zero, 0, &blend, ULW_ALPHA) == 0 {
                    log("the overlay could not be drawn");
                }
                SelectObject(memory, old);
                DeleteObject(bitmap);
            }
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
        }
    }

    // ---------- Mouse ----------

    fn point(&self, p: (f32, f32)) -> egui::Pos2 {
        let from = (self.rect.x - self.shift.0 - self.area.x, self.rect.y - self.shift.1 - self.area.y);
        pos2((p.0 + from.0) / self.scale, (p.1 + from.1) / self.scale)
    }

    fn pressed(&mut self, p: (f32, f32)) {
        self.press = Some(Press { mouse: win::cursor(), window: (self.rect.x, self.rect.y), dragging: false });
        self.button(p, true);
    }

    fn button(&mut self, p: (f32, f32), pressed: bool) {
        let pos = self.point(p);
        self.events.extend([Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
        self.dirty = true;
    }

    fn moved(&mut self, p: (f32, f32)) {
        if self.mouse.replace(p) == Some(p) {
            return;
        }
        if !self.hovering {
            self.hovering = true;
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
            unsafe { TrackMouseEvent(&mut track) };
        }
        let on_control = self.on_control;
        if let Some(Press { mouse: start, window, dragging }) = &mut self.press {
            let now = win::cursor();
            let by = (now.0 - start.0, now.1 - start.1);
            if !on_control && (*dragging || by.0.hypot(by.1) >= DRAG_FROM) {
                *dragging = true;
                let step = (window.0 + by.0 - self.rect.x, window.1 + by.1 - self.rect.y);
                for r in self.parts.iter_mut().chain([&mut self.rect]) {
                    (r.x, r.y) = (r.x + step.0, r.y + step.1);
                }
                self.shift = (self.shift.0 + step.0, self.shift.1 + step.1);
                unsafe { SetWindowPos(self.window, null_mut(), self.rect.x as i32, self.rect.y as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
                return;
            }
        }
        self.events.push(Event::PointerMoved(self.point(p)));
        self.dirty = true;
    }

    fn released(&mut self, p: (f32, f32)) {
        if let Some(Press { dragging: true, .. }) = self.press.take() {
            // The place is for items whose card is not found.
            if let (true, None) = (self.stays(), &self.card) {
                self.core.save_overlay_position(Position { x: self.rect.x as f64, y: self.rect.y as f64 });
            }
            self.events.push(Event::PointerGone);
        }
        self.button(p, false);
    }

    fn mouse_left(&mut self) {
        self.hovering = false;
        self.mouse = None;
        self.events.push(Event::PointerGone);
        self.dirty = true;
    }

    // ---------- Closing and staying on top ----------

    fn hide(&mut self) {
        *self.open.lock().unwrap() = false;
        (self.visible, self.fresh, self.press, self.card) = (false, false, None, None);
        self.leave.clear();
        self.events.clear();
        unsafe {
            KillTimer(self.window, LEAVE_TIMER);
            KillTimer(self.window, TOP_TIMER);
            KillTimer(self.window, CARD_TIMER);
            ShowWindow(self.window, SW_HIDE);
        }
    }

    /// Only the position of the mouse is read.
    fn watch_mouse(&mut self) {
        if self.press.is_some() {
            return;
        }
        let mouse = win::cursor();
        let on_item = ITEM_RADIUS * win::screen_at(self.item.0, self.item.1).1;
        self.set_through((mouse.0 - self.item.0).hypot(mouse.1 - self.item.1) < on_item);
        // On its way to one of the boxes, the mouse may move away from the other one.
        let left = self.leave.iter_mut().zip(&self.parts).map(|(w, part)| w.left(mouse, *part)).filter(|left| *left).count();
        if left > 0 && left == self.leave.len() {
            self.hide();
        }
    }

    fn raise(&self) {
        unsafe { SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    /// Windows sometimes drops "always on top" after Alt+Tab: raise the overlay when the game comes back.
    fn stay_on_top(&mut self) {
        let front = win::game_in_front();
        if front && !self.game_was_front {
            unsafe { SetWindowPos(self.window, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            self.raise();
        }
        self.game_was_front = front;
    }
}

/// The pixels of the card.
fn part_of(s: &Small, c: &GameCard, area: Rect, unit: f32) -> Vec<u8> {
    let at = |v: f32, max: usize| (v / unit).round().clamp(0.0, max as f32) as usize;
    let (x0, x1) = (at(c.rect.x - area.x, s.width), at(c.rect.x + c.rect.w - area.x, s.width));
    let rows = at(c.rect.y - area.y, s.height)..at(c.rect.y + c.rect.h - area.y, s.height);
    rows.flat_map(|y| &s.pixels[y * s.width + x0..y * s.width + x1]).copied().collect()
}

pub struct Picture {
    /// Place in the game's picture, in pixels.
    pub x: f32,
    pub y: f32,
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
    /// The boxes, also in the game's picture.
    pub parts: Vec<Rect>,
    pub actions: Vec<card::Action>,
    /// The mouse is on a button: pressing it must not move the window.
    pub on_control: bool,
    /// Something still moves (e.g. scrolling).
    pub again: bool,
}

/// Lays out the boxes until their places are known, then draws them.
#[allow(clippy::too_many_arguments)]
pub fn render(ctx: &egui::Context, raster: &mut Raster, content: &Content, theme: &Theme, art: Option<&card::Art>, spot: &card::Spot, scale: f32, area: (f32, f32), wide_height: &mut f32, events: Vec<Event>) -> Picture {
    let mut events = Some(events);
    let mut parts: Vec<egui::Rect> = Vec::new();
    let mut actions = Vec::new();
    let mut on_control = false;
    let mut output = None;
    for _ in 0..5 {
        let mut input = RawInput { screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(area.0 / scale, area.1 / scale))), events: events.take().unwrap_or_default(), focused: true, ..Default::default() };
        input.time = Some(base::util::now_ms() as f64 / 1000.0 % 1e6);
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let before = *wide_height;
        let mut now = Vec::new();
        let mut out = ctx.run_ui(input, |ui| {
            let res = card::show(ui, content, theme, art, spot, wide_height);
            now = res.parts;
            on_control = res.on_control;
            actions.extend(res.actions);
        });
        raster.update(std::mem::take(&mut out.textures_delta));
        let done = now == parts && *wide_height == before;
        parts = now;
        output = Some(out);
        if done {
            break;
        }
    }
    let out = output.expect("at least one pass");
    // A card at the upper edge begins above the screen, perhaps on another screen.
    let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(area.0 / scale, area.1 / scale));
    let all = parts.iter().copied().reduce(egui::Rect::union).unwrap_or(egui::Rect::ZERO).intersect(screen);
    let (x, y) = ((all.left() * scale).floor(), (all.top() * scale).floor());
    let (width, height) = (((all.right() * scale).ceil() - x).max(1.0) as usize, ((all.bottom() * scale).ceil() - y).max(1.0) as usize);
    let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
    let again = ctx.has_requested_repaint() && ctx.input(|i| i.smooth_scroll_delta().y != 0.0);
    let parts = parts.iter().map(|r| Rect { x: r.left() * scale, y: r.top() * scale, w: r.width() * scale, h: r.height() * scale }).collect();
    Picture { x, y, width, height, bgra: raster.draw(&shapes, out.pixels_per_point, (x, y), width, height), parts, actions, on_control, again }
}
