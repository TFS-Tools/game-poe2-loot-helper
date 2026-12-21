//! The item check window above the game, and the hotkey. Both live on one thread with its own Windows messages.
//!
//! The window appears without taking the keyboard from the game. It is one picture with transparency, so
//! nothing invisible lies above the game, and it needs no graphics context.
use crate::{
    card,
    core::{log, Content, Core},
    hotkey,
    place::{beside_item, on_screen, LeaveWatch, Rect},
    raster::Raster,
    theme::Theme,
    win,
};
use eframe::egui::{self, pos2, vec2, Event, Modifiers, PointerButton, RawInput};
use engine::store::Position;
use std::{
    cell::RefCell,
    ptr::null_mut,
    sync::{mpsc, Arc, Mutex},
    thread,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE},
        WindowsAndMessaging::*,
    },
};

const WM_WAKE: u32 = WM_APP + 1;
const HOTKEY: i32 = 1;
const LEAVE_TIMER: usize = 1;
const TOP_TIMER: usize = 2;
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

struct Overlay {
    core: Arc<Core>,
    window: HWND,
    open: Arc<Mutex<bool>>,
    content: Option<Content>,
    ctx: egui::Context,
    raster: Raster,
    theme: Option<Theme>,
    /// Mouse and wheel since the last picture.
    events: Vec<Event>,
    rect: Rect,
    scale: f32,
    /// Where the mouse was when the hotkey was pressed.
    item: (f32, f32),
    fresh: bool,
    visible: bool,
    leave: Option<LeaveWatch>,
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
    let class = win::wide("PoE2CompanionOverlay");
    let instance = GetModuleHandleW(null_mut());
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(on_message);
    wc.hInstance = instance;
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    RegisterClassW(&wc);
    let title = win::wide("PoE2 Build Companion – item check");
    CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), instance, null_mut())
}

unsafe fn run(inbox: mpsc::Receiver<Order>) {
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == WM_HOTKEY {
            with(|o| {
                o.item = win::cursor();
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
            // Active while it is used, so that buttons and Esc work above a fullscreen game.
            SetForegroundWindow(window);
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
        WM_KEYDOWN if w == VK_ESCAPE as usize => {
            with(Overlay::hide);
        }
        WM_TIMER => {
            with(|o| if w == LEAVE_TIMER { o.watch_mouse() } else { o.stay_on_top() });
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
            events: Vec::new(),
            rect: Rect::default(),
            scale: 1.0,
            item: win::cursor(),
            fresh: false,
            visible: false,
            leave: None,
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
                self.leave = None;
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
        self.core.state().stored.settings.overlay_stays || std::env::var_os("COMPANION_TEST").is_some()
    }

    // ---------- Drawing ----------

    fn draw_if_needed(&mut self) {
        if !std::mem::take(&mut self.dirty) || !*self.open.lock().unwrap() {
            return;
        }
        let Some(content) = self.content.clone() else { return };
        let state = self.core.state();
        if self.theme.as_ref() != Some(&state.theme) {
            state.theme.apply(&self.ctx);
            self.ctx.set_fonts(state.theme.fonts());
            self.theme = Some(state.theme.clone());
        }
        let (at, stays) = (self.place_for_screen(), self.stays());
        let (area, scale) = win::screen_at(at.0, at.1);
        let area = Rect { x: area[0], y: area[1], w: area[2], h: area[3] };
        self.scale = scale * state.theme.overlay_size;
        let picture = render(&self.ctx, &mut self.raster, &content, &state.theme, self.scale, area.h, std::mem::take(&mut self.events));
        let size = (picture.width as f32, picture.height as f32);
        let origin = if self.visible && (stays || !self.fresh) {
            on_screen((self.rect.x, self.rect.y), size, area)
        } else if !stays {
            beside_item(self.item, size, area)
        } else {
            let saved = state.stored.settings.overlay_position.map(|p| (p.x as f32, p.y as f32));
            on_screen(saved.unwrap_or((self.item.0 + 18.0, self.item.1 - 40.0)), size, area)
        };
        self.rect = Rect { x: origin.0.round(), y: origin.1.round(), w: size.0, h: size.1 };
        self.present(&picture);
        self.on_control = picture.on_control;
        if self.fresh {
            self.fresh = false;
            self.leave = (!stays).then(|| LeaveWatch::new(self.item, scale));
        }
        unsafe {
            if !self.visible {
                self.visible = true;
                self.game_was_front = win::game_in_front();
                ShowWindow(self.window, SW_SHOWNOACTIVATE); // the game keeps the keyboard
                SetTimer(self.window, LEAVE_TIMER, 80, None);
                SetTimer(self.window, TOP_TIMER, 1000, None);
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

    /// The point that decides on which screen the overlay is.
    fn place_for_screen(&self) -> (f32, f32) {
        if self.visible && (self.stays() || !self.fresh) {
            return (self.rect.x + self.rect.w / 2.0, self.rect.y + 20.0);
        }
        let saved = self.core.state().stored.settings.overlay_position;
        saved.filter(|_| self.stays()).map_or(self.item, |p| (p.x as f32 + 20.0, p.y as f32 + 20.0))
    }

    fn act(&mut self, action: card::Action) {
        match action {
            card::Action::Close => self.hide(),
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
        pos2(p.0 / self.scale, p.1 / self.scale)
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
                (self.rect.x, self.rect.y) = (window.0 + by.0, window.1 + by.1);
                unsafe { SetWindowPos(self.window, null_mut(), self.rect.x as i32, self.rect.y as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
                return;
            }
        }
        self.events.push(Event::PointerMoved(self.point(p)));
        self.dirty = true;
    }

    fn released(&mut self, p: (f32, f32)) {
        if let Some(Press { dragging: true, .. }) = self.press.take() {
            // The place is only remembered while the overlay stays open.
            if self.stays() {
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
        self.return_focus();
    }

    // ---------- Closing and staying on top ----------

    fn hide(&mut self) {
        *self.open.lock().unwrap() = false;
        (self.visible, self.leave, self.press) = (false, None, None);
        self.events.clear();
        self.return_focus();
        unsafe {
            KillTimer(self.window, LEAVE_TIMER);
            KillTimer(self.window, TOP_TIMER);
            ShowWindow(self.window, SW_HIDE);
        }
    }

    /// Gives the keyboard back to the game if a click made the overlay active.
    fn return_focus(&self) {
        if unsafe { GetForegroundWindow() } == self.window && !win::focus_game() {
            log("the game could not get the focus back");
        }
    }

    /// Only the position of the mouse is read.
    fn watch_mouse(&mut self) {
        if self.press.is_some() {
            return;
        }
        let rect = self.rect;
        if self.leave.as_mut().is_some_and(|w| w.left(win::cursor(), rect)) {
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

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
    pub actions: Vec<card::Action>,
    /// The mouse is on a button: pressing it must not move the window.
    pub on_control: bool,
    /// Something still moves (e.g. scrolling).
    pub again: bool,
}

/// Lays out the card until its size is known, then draws it. Taller than the screen: it scrolls.
pub fn render(ctx: &egui::Context, raster: &mut Raster, content: &Content, theme: &Theme, scale: f32, max_height: f32, events: Vec<Event>) -> Picture {
    let mut events = Some(events);
    let mut size = vec2(card::WIDTH, 100.0);
    let mut actions = Vec::new();
    let mut on_control = false;
    let mut output = None;
    let limit = (max_height / scale).floor();
    for _ in 0..4 {
        let mut input = RawInput { screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(card::WIDTH, limit))), events: events.take().unwrap_or_default(), focused: true, ..Default::default() };
        input.time = Some(base::util::now_ms() as f64 / 1000.0 % 1e6);
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let mut new = size;
        let mut out = ctx.run_ui(input, |ui| {
            let res = card::show(ui, content, theme, limit);
            new = res.size;
            on_control = res.on_control;
            actions.extend(res.actions);
        });
        raster.update(std::mem::take(&mut out.textures_delta));
        let done = new == size;
        size = new;
        output = Some(out);
        if done {
            break;
        }
    }
    let out = output.expect("at least one pass");
    let (width, height) = ((size.x * scale).ceil().max(1.0) as usize, (size.y * scale).ceil().max(1.0) as usize);
    let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
    let again = ctx.has_requested_repaint() && ctx.input(|i| i.smooth_scroll_delta().y != 0.0);
    Picture { width, height, bgra: raster.draw(&shapes, out.pixels_per_point, width, height), actions, on_control, again }
}
