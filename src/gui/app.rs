//! 窗口与消息。
//! 约定：处理消息期间 `App` 处于借用状态，任何会让 Windows 立刻回调窗口过程的操作
//! （改窗口大小、建子窗口、弹菜单等）都放进 `ops`，等借用结束后再执行。
use super::pages::{self, CAPTION};
use super::paint::*;
use super::server;
use super::state::*;
use super::sys;
use super::ui::*;
use clockcola::core::api;
use clockcola::core::model::*;
use clockcola::core::store::*;
use clockcola::core::time::*;
use clockcola::ipc::{self, wide};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, ExitProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Controls::{EM_LIMITTEXT, EM_SETSEL, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW: u32 = WM_APP + 3;

type Op = Box<dyn FnOnce()>;

/// 一个自绘窗口的画面与指针状态
struct View {
    hwnd: HWND,
    s: f32,
    w: i32,
    h: i32,
    items: Vec<Item>,
    hits: Vec<Hit>,
    hover: Option<Act>,
    down: Option<Act>,
}
impl View {
    fn new() -> View {
        View { hwnd: null_mut(), s: 1.0, w: 0, h: 0, items: vec![], hits: vec![], hover: None, down: None }
    }
    fn measure(&mut self) {
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        (self.w, self.h) = (rc.right, rc.bottom);
        self.s = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
    }
    fn at(&self, x: i32, y: i32) -> Option<&Act> {
        self.hits.iter().rev().find(|h| h.r.has(x, y)).map(|h| &h.act)
    }
    /// 换上新画面，只让变化的部分重画
    fn swap(&mut self, items: Vec<Item>, hits: Vec<Hit>) {
        let old = std::mem::replace(&mut self.items, items);
        for i in 0..old.len().max(self.items.len()) {
            let (a, b) = (old.get(i), self.items.get(i));
            if a != b {
                for it in [a, b].into_iter().flatten() {
                    let c = it.bounds.and(it.clip);
                    if !c.empty() {
                        unsafe { InvalidateRect(self.hwnd, &c.win(), 0) };
                    }
                }
            }
        }
        self.hits = hits;
    }
}

struct App {
    st: State,
    ren: Renderer,
    th: Theme,
    main: View,
    pop: View,
    /// 弹窗正在创建
    pop_pending: bool,
    /// 键盘焦点所在的控件
    focus: Option<Act>,
    edit: HWND,
    edit_at: Option<RectI>,
    edit_brush: HBRUSH,
    edit_font: i32,
    visible: bool,
    tray_msg: u32,
    tip: String,
    playing: Option<String>,
    /// 进入小窗前的窗口位置
    place: Option<WINDOWPLACEMENT>,
    ops: Vec<Op>,
}
thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn run(background: bool) {
    unsafe {
        let class = wide(&ipc::instance());
        let lock = CreateMutexW(null(), 1, wide(&format!("{}.lock", ipc::instance())).as_ptr());
        let mut mine = GetLastError() != ERROR_ALREADY_EXISTS;
        for _ in 0..50 {
            if mine {
                break;
            }
            let h = FindWindowW(class.as_ptr(), null());
            if !h.is_null() {
                // 已经在运行：把那个窗口叫出来。它答应（返回 1）才算数；正在退出的不会答应，继续等
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                AllowSetForegroundWindow(pid);
                let mut ok = 0;
                SendMessageTimeoutW(h, WM_SHOW, !background as usize, 0, SMTO_ABORTIFHUNG, 3000, &mut ok);
                if ok == 1 {
                    return;
                }
            }
            // 有锁没窗口：另一个正在启动或正在退出。等它；它退出后锁归本进程
            mine = matches!(WaitForSingleObject(lock, 100), WAIT_OBJECT_0 | WAIT_ABANDONED);
        }
        if !mine {
            return;
        }
        let (store, note) = Store::load(ipc::data_dir().join("state.json"));
        let mut st = State::new(store);
        st.autostart = sys::autostart();
        if let Some(n) = note {
            st.toast = Some((n, st.now + 15_000));
        }
        let hinst = GetModuleHandleW(null());
        let icon = LoadImageW(hinst, 1 as _, IMAGE_ICON, 48, 48, 0);
        st.icon = icon as usize;
        let mut wc: WNDCLASSEXW = zeroed();
        wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = class.as_ptr();
        wc.hIcon = LoadImageW(hinst, 1 as _, IMAGE_ICON, 32, 32, 0);
        wc.hIconSm = LoadImageW(hinst, 1 as _, IMAGE_ICON, 16, 16, 0);
        RegisterClassExW(&wc);
        let pop_class = wide(&format!("{}.popup", ipc::instance()));
        wc.lpszClassName = pop_class.as_ptr();
        wc.style = CS_DROPSHADOW;
        RegisterClassExW(&wc);

        let place = st.store.d.window;
        let app = App {
            st, ren: Renderer::new(), th: Theme::new(false, sys::accent()), main: View::new(), pop: View::new(), pop_pending: false,
            focus: None, edit: null_mut(), edit_at: None, edit_brush: null_mut(), edit_font: 0, visible: false,
            tray_msg: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), tip: String::new(), playing: None,
            place: None, ops: vec![],
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        let main = CreateWindowExW(0, class.as_ptr(), wide("ClockCola").as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT, CW_USEDEFAULT, 1060, 740, null_mut(), null_mut(), hinst, null());
        if main.is_null() {
            return;
        }
        server::MAIN.store(main as isize, Ordering::Release);
        let mut show = SW_SHOW;
        if let Some((x, y, w, h, max)) = place {
            let mut p: WINDOWPLACEMENT = zeroed();
            p.length = size_of::<WINDOWPLACEMENT>() as u32;
            p.showCmd = SW_HIDE as u32;
            p.rcNormalPosition = RECT { left: x, top: y, right: x + w, bottom: y + h };
            set_place(main, &p);
            if max {
                show = SW_SHOWMAXIMIZED;
            }
        } else {
            let k = GetDpiForWindow(main) as i32;
            SetWindowPos(main, null_mut(), 0, 0, 1060 * k / 96, 740 * k / 96, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        with(|a| {
            a.main.hwnd = main;
            a.main.measure();
            // 从托盘第一次打开时按上次的状态最大化
            a.st.maximized = show == SW_SHOWMAXIMIZED;
            a.load_theme();
            a.tray(NIM_ADD);
            if let Err(e) = server::start() {
                a.st.api_err = format!("接口启动失败：{e}");
            }
            a.after();
        });
        if !background {
            ShowWindow(main, show);
        }
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            // 文本框里的回车、Esc、Tab 交给对话框处理；输入法组字时的按键是 VK_PROCESSKEY，不受影响
            if m.message == WM_KEYDOWN && [VK_RETURN, VK_ESCAPE, VK_TAB].contains(&(m.wParam as u16)) {
                let mut mine = false;
                with(|a| {
                    if !a.edit.is_null() && m.hwnd == a.edit {
                        mine = true;
                        a.key(m.wParam as u16);
                        a.after();
                    }
                });
                if mine {
                    continue;
                }
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// 借用 App 执行，然后执行积攒的窗口操作。重入时（正被借用）返回 None。
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    let r = APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|a| (f(a), std::mem::take(&mut a.ops)))));
    let (t, ops) = r?;
    ops.into_iter().for_each(|o| o());
    Some(t)
}
unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match with(|a| a.message(h, m, w, l)).flatten() {
        Some(r) => r,
        None => DefWindowProcW(h, m, w, l),
    }
}
/// 恢复窗口位置。目标在另一块缩放不同的屏幕上时，第一次会触发 WM_DPICHANGED 把大小再乘一遍缩放；
/// 此时窗口已在目标屏上，再设一次就是准确的大小。
unsafe fn set_place(h: HWND, p: &WINDOWPLACEMENT) {
    SetWindowPlacement(h, p);
    SetWindowPlacement(h, p);
}
fn xy(l: LPARAM) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
fn ctrl() -> bool {
    unsafe { GetKeyState(VK_CONTROL as i32) < 0 }
}

impl App {
    fn op(&mut self, f: impl FnOnce() + 'static) {
        self.ops.push(Box::new(f));
    }

    // ---------- 消息分发 ----------

    fn message(&mut self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        // 主窗口登记之后，其他句柄都属于提醒弹窗；它在创建和销毁途中（尚未登记或已注销）一律走默认处理
        if !self.main.hwnd.is_null() && h != self.main.hwnd {
            return if h == self.pop.hwnd { self.pop_message(m, l) } else { None };
        }
        if m == self.tray_msg {
            self.tray(NIM_ADD);
            return Some(0);
        }
        match m {
            WM_NCCALCSIZE if w != 0 => unsafe {
                // 去掉系统标题栏，保留左右和底部的拉伸边框
                let p = &mut *(l as *mut NCCALCSIZE_PARAMS);
                let top = p.rgrc[0].top;
                DefWindowProcW(h, m, w, l);
                p.rgrc[0].top = top;
                if IsZoomed(h) != 0 {
                    let d = GetDpiForWindow(h);
                    p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d);
                }
                return Some(0);
            },
            WM_CREATE => {
                let hw = h as isize;
                self.op(move || unsafe {
                    SetWindowPos(hw as _, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                });
                return None;
            }
            WM_NCHITTEST => return self.hit_test(h, l),
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => unsafe {
                if !self.visible {
                    self.after();
                }
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(h, &mut ps);
                let d = ps.rcPaint;
                let bg = if self.st.compact.is_some() { self.th.card } else { self.th.bg };
                self.ren.paint(dc, RectI { l: d.left, t: d.top, r: d.right, b: d.bottom }, bg, &self.main.items);
                EndPaint(h, &ps);
                return Some(0);
            },
            WM_CTLCOLOREDIT => unsafe {
                let c = |v: Color| (v & 0xff) << 16 | v & 0xff00 | v >> 16 & 0xff;
                SetTextColor(w as HDC, c(self.th.t1));
                SetBkColor(w as HDC, c(self.th.ctl));
                if self.edit_brush.is_null() {
                    self.edit_brush = CreateSolidBrush(c(self.th.ctl));
                }
                return Some(self.edit_brush as LRESULT);
            },
            WM_COMMAND if l as HWND == self.edit && (w >> 16) as u32 == EN_CHANGE => {
                let t = self.edit_text();
                if let Some(d) = &mut self.st.dlg {
                    d.text = t;
                    d.scroll = 0.0;
                    d.err.clear();
                }
            }
            WM_SIZE => {
                self.main.measure();
                self.st.maximized = w as u32 == SIZE_MAXIMIZED;
                self.main.items.clear();
                unsafe { InvalidateRect(h, null(), 0) };
            }
            WM_DPICHANGED => {
                let rc = unsafe { *(l as *const RECT) };
                let hw = h as isize;
                self.op(move || unsafe {
                    SetWindowPos(hw as _, null_mut(), rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, SWP_NOZORDER | SWP_NOACTIVATE);
                });
                self.main.measure();
            }
            WM_GETMINMAXINFO => unsafe {
                let s = GetDpiForWindow(h).max(96) as i32;
                let (mw, mh) = if self.st.compact.is_some() { (210, 140) } else { (400, 480) };
                (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: mw * s / 96, y: mh * s / 96 };
                return Some(0);
            },
            // 显示的时候不一定有这条通知（例如直接最大化显示），所以“变为可见”由 after() 向系统核对
            WM_SHOWWINDOW => {
                if w == 0 {
                    self.visible = false;
                    self.main.items = Vec::new();
                    self.main.hits = Vec::new();
                    self.ren.release();
                }
            }
            WM_ACTIVATE => {
                self.st.active = w & 0xffff != 0;
                if !self.st.active {
                    self.st.fly = None;
                    self.commit_num();
                }
                self.after();
                return None;
            }
            WM_EXITSIZEMOVE => self.remember_place(),
            WM_TIMER => {}
            WM_TIMECHANGE => {
                self.tick();
                self.st.store.reschedule_alarms(self.st.now);
            }
            WM_POWERBROADCAST | WM_DISPLAYCHANGE => {}
            WM_SETTINGCHANGE => self.load_theme(),
            server::WM_IPC => {
                for q in server::take() {
                    let r = self.remote(&q.method, &q.params);
                    let _ = q.reply.send(r);
                }
            }
            WM_SHOW => {
                if server::CLOSING.load(Ordering::Acquire) {
                    return Some(0);
                }
                if w != 0 {
                    self.show();
                }
                return Some(1);
            }
            server::WM_EXIT => {
                self.exit();
                return Some(0);
            }
            WM_TRAY => match l as u32 {
                WM_LBUTTONUP => self.show(),
                WM_RBUTTONUP => self.tray_menu(),
                _ => return Some(0),
            },
            WM_CLOSE => {
                if self.st.store.d.settings.close_to_tray {
                    self.hide();
                } else {
                    self.exit();
                }
            }
            WM_ENDSESSION if w != 0 => {
                self.remember_place();
                let _ = self.st.store.save();
                return Some(0);
            }
            WM_DESTROY => {
                self.tray(NIM_DELETE);
                sys::play("", false);
                self.op(|| unsafe { PostQuitMessage(0) });
                return Some(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = xy(l);
                self.track(TME_LEAVE);
                self.moved(x, y);
            }
            WM_NCMOUSEMOVE => {
                let a = match w as u32 {
                    HTMINBUTTON => Some(Act::WinMin),
                    HTMAXBUTTON => Some(Act::WinMax),
                    HTCLOSE => Some(Act::WinClose),
                    _ => None,
                };
                self.track(TME_LEAVE | TME_NONCLIENT);
                let own = a.is_some();
                self.main.hover = a;
                self.after();
                return own.then_some(0);
            }
            WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                self.main.hover = None;
                if self.st.drag.is_none() {
                    self.st.mouse = (-1.0, -1.0);
                }
            }
            WM_NCLBUTTONDOWN => {
                self.st.fly = None;
                if [HTMINBUTTON, HTMAXBUTTON, HTCLOSE].contains(&(w as u32)) {
                    self.main.down = self.main.hover.clone();
                } else {
                    self.after();
                    return None;
                }
            }
            WM_NCLBUTTONUP => {
                let d = self.main.down.take();
                if d.is_none() || d != self.main.hover {
                    return None;
                }
                self.act(d.unwrap());
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => self.press(l),
            WM_LBUTTONUP => self.release(l),
            WM_CAPTURECHANGED => {
                self.st.drag = None;
                self.main.down = None;
            }
            WM_RBUTTONUP => self.context(l),
            WM_MOUSEWHEEL => self.wheel((w >> 16) as i16 as f32 / 120.0),
            WM_KEYDOWN => self.key(w as u16),
            WM_CHAR => self.char(w as u32),
            _ => return None,
        }
        self.after();
        Some(0)
    }

    fn hit_test(&self, h: HWND, l: LPARAM) -> Option<LRESULT> {
        unsafe {
            let d = DefWindowProcW(h, WM_NCHITTEST, 0, l);
            if d != HTCLIENT as isize {
                return Some(d);
            }
            let (x, y) = xy(l);
            let mut p = POINT { x, y };
            ScreenToClient(h, &mut p);
            let s = self.main.s;
            if IsZoomed(h) == 0 && (p.y as f32) < 6.0 * s {
                let edge = (10.0 * s) as i32;
                let t = if p.x < edge { HTTOPLEFT } else if p.x > self.main.w - edge { HTTOPRIGHT } else { HTTOP };
                return Some(t as isize);
            }
            let compact = self.st.compact.is_some();
            if !compact && (p.y as f32) >= CAPTION * s {
                return Some(HTCLIENT as isize);
            }
            let under = |a: &Act| self.main.hits.iter().any(|h| &h.act == a && h.r.has(p.x, p.y));
            let t = if !compact && under(&Act::WinMin) {
                HTMINBUTTON
            } else if !compact && under(&Act::WinMax) {
                HTMAXBUTTON
            } else if !compact && under(&Act::WinClose) {
                HTCLOSE
            } else {
                match self.main.at(p.x, p.y) {
                    None | Some(Act::Block | Act::Dismiss) => HTCAPTION,
                    _ => HTCLIENT,
                }
            };
            Some(t as isize)
        }
    }
    fn track(&self, flags: u32) {
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: flags, hwndTrack: self.main.hwnd, dwHoverTime: 0 };
        unsafe { TrackMouseEvent(&mut t) };
    }

    // ---------- 每次处理完消息后的收尾 ----------

    fn tick(&mut self) {
        self.st.now = now_ms();
        self.st.store.tick(self.st.now, tick_ms());
    }
    fn after(&mut self) {
        self.tick();
        self.visible = unsafe { IsWindowVisible(self.main.hwnd) } != 0;
        for e in std::mem::take(&mut self.st.store.events) {
            server::broadcast(e.kind, &e.data, &iso(self.st.now));
            if let Some(k) = e.ring {
                self.st.rings.retain(|r| r.ring.kind != k.kind);
                let until = if k.sticky { i64::MAX } else { self.st.now + 12 * SEC };
                if !k.sticky {
                    sys::play(&k.sound, false);
                    self.playing = None;
                }
                self.st.rings.push(Live { ring: k, until, quiet: self.st.now + 3 * MIN });
            }
        }
        if self.st.store.dirty {
            if let Err(e) = self.st.store.save() {
                self.st.say(format!("数据没能存盘：{e}"));
            }
        }
        let now = self.st.now;
        self.st.rings.retain(|r| r.until > now);
        self.update_sound();
        self.update_popup();
        self.st.toast.take_if(|t| t.1 <= now);
        // 正在看的内容被删掉（例如由外部接口）时退回列表
        let gone = |t: Option<Target>, st: &State| match t {
            Some(Target::Countdown(i)) => st.store.timer(i).is_none() && st.store.task(i).is_none_or(|t| t.done),
            Some(Target::Focus) => st.store.d.focus.run.is_none(),
            _ => false,
        };
        if gone(self.st.expanded, &self.st) {
            self.st.expanded = None;
        }
        if gone(self.st.compact, &self.st) {
            self.leave_compact();
        }
        self.refresh();
        self.schedule();
        self.update_tip();
    }
    /// 算出下次需要醒来的时刻。窗口不可见时只为到点的事醒来。
    fn schedule(&mut self) {
        let st = &self.st;
        let now = st.now;
        let mut next = st.store.next_due().unwrap_or(i64::MAX);
        next = st.rings.iter().flat_map(|r| [r.until, r.quiet]).filter(|t| *t > now).fold(next, i64::min);
        if self.visible && unsafe { IsIconic(self.main.hwnd) } == 0 {
            next = next.min((now / MIN + 1) * MIN);
            if let Some(t) = &st.toast {
                next = next.min(t.1);
            }
            if st.drag.as_ref().is_some_and(|d| d.live) {
                next = next.min(now + 30);
            }
            let sw = st.page == Page::Stopwatch && st.compact.is_none() || st.compact == Some(Target::Stopwatch);
            if sw && st.store.d.stopwatch.since.is_some() {
                next = next.min(now + 30);
            }
            // 每个走动的倒计时各自在整秒处跳字；相距很近的合并成一次
            let end = |r: &Run| if let Run::Running { end_at } = r { Some(*end_at) } else { None };
            let show_list = st.page == Page::Countdown || st.compact.is_some() || st.expanded.is_some();
            let lefts = st.store.d.focus.run.iter().filter_map(|f| end(&f.run))
                .chain(st.store.d.timers.iter().filter(|_| show_list).filter_map(|t| end(&t.run)))
                .chain(st.store.d.tasks.iter().filter(|t| show_list && !t.done).filter_map(|t| t.due));
            for e in lefts {
                next = next.min(now + ((e - now).rem_euclid(SEC) + 2).max(60));
            }
        }
        unsafe {
            if next == i64::MAX {
                KillTimer(self.main.hwnd, 1);
            } else {
                SetTimer(self.main.hwnd, 1, (next - now).clamp(10, 6 * HOUR) as u32, None);
            }
        }
    }
    fn refresh(&mut self) {
        if !self.visible || self.main.w == 0 {
            return;
        }
        let v = &self.main;
        let mut pass = 0;
        let (items, hits, edit) = loop {
            let mut ui = Ui {
                ren: &mut self.ren, th: &self.th, s: v.s, w: v.w as f32 / v.s, h: v.h as f32 / v.s, items: Vec::with_capacity(v.items.len()),
                hits: Vec::with_capacity(v.hits.len()), clip: RectI { l: 0, t: 0, r: v.w, b: v.h }, hover: v.hover.clone(), down: v.down.clone(),
                focus: self.focus.clone(), edit: None,
            };
            let (content, view) = pages::build(&self.st, &mut ui);
            let out = (ui.items, ui.hits, ui.edit);
            (self.st.content_h, self.st.view_h) = (content, view);
            let max = (content - view).max(0.0);
            pass += 1;
            if self.st.scroll <= max || pass > 1 {
                break out;
            }
            self.st.scroll = max;
        };
        self.main.swap(items, hits);
        self.place_edit(edit);
    }

    // ---------- 文本框（系统 EDIT 控件） ----------

    fn edit_text(&self) -> String {
        let mut b = [0u16; 512];
        let n = unsafe { GetWindowTextW(self.edit, b.as_mut_ptr(), 512) };
        String::from_utf16_lossy(&b[..n as usize])
    }
    fn place_edit(&mut self, want: Option<R>) {
        let s = self.main.s;
        // 弹出菜单打开时先藏起来，免得盖在菜单上（底下画着同样的文字）
        let want = want.filter(|_| self.st.fly.is_none()).map(|q| {
            let p = |v: f32| (v * s).round() as i32;
            RectI { l: p(q.x), t: p(q.y), r: p(q.right()), b: p(q.bottom()) }
        });
        if want == self.edit_at {
            return;
        }
        self.edit_at = want;
        let (main, old) = (self.main.hwnd as isize, self.edit as isize);
        let Some(q) = want else {
            if self.st.dlg.is_none() {
                self.edit = null_mut();
                self.op(move || unsafe {
                    DestroyWindow(old as _);
                    SetFocus(main as _);
                });
            } else {
                self.op(move || unsafe {
                    ShowWindow(old as _, SW_HIDE);
                    SetFocus(main as _);
                });
            }
            return;
        };
        let d = self.st.dlg.as_ref().unwrap();
        let first = matches!(d.kind, DlgKind::City | DlgKind::Task | DlgKind::Deadline(None));
        let (text, px) = (d.text.clone(), (14.0 * s).round() as i32);
        let font = self.ren.font(Face::Text, px) as isize;
        self.op(move || unsafe {
            let mut e = old as HWND;
            if e.is_null() {
                e = CreateWindowExW(0, wide("EDIT").as_ptr(), wide(&text).as_ptr(), WS_CHILD | ES_AUTOHSCROLL as u32, 0, 0, 0, 0, main as _, null_mut(), null_mut(), null());
                with(|a| a.edit = e);
                SendMessageW(e, EM_LIMITTEXT, 200, 0);
            }
            SendMessageW(e, WM_SETFONT, font as usize, 0);
            SetWindowPos(e, null_mut(), q.l, q.t, q.r - q.l, q.b - q.t, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if first && old == 0 {
                SetFocus(e);
                SendMessageW(e, EM_SETSEL, 0, -1);
            }
        });
        self.edit_font = px;
    }

    // ---------- 鼠标 ----------

    fn moved(&mut self, x: i32, y: i32) {
        let s = self.main.s;
        self.st.mouse = (x as f32 / s, y as f32 / s);
        self.main.hover = self.main.at(x, y).cloned();
        if let Some(d) = &mut self.st.drag {
            let m = self.st.mouse;
            if !d.live && (m.0 - d.start.0).hypot(m.1 - d.start.1) > 5.0 {
                d.live = true;
                self.main.down = None;
            }
        }
        self.drag_target();
    }
    /// 拖拽中：靠近上下边缘时滚动，并按被拖卡片的中心找最近的位置
    fn drag_target(&mut self) {
        let Some(d) = self.st.drag.as_ref().filter(|d| d.live) else { return };
        let (w, h) = (self.main.w as f32 / self.main.s, self.main.h as f32 / self.main.s);
        let m = self.st.mouse;
        let edge = 48.0;
        let by = if m.1 < CAPTION + edge { m.1 - CAPTION - edge } else if m.1 > h - edge { m.1 - h + edge } else { 0.0 };
        let max = (self.st.content_h - self.st.view_h).max(0.0);
        self.st.scroll = (self.st.scroll + by.clamp(-edge, edge) * 0.35).clamp(0.0, max);
        let nav = if w >= pages::WIDE { pages::NAV_W } else if w >= 641.0 { 48.0 } else { 0.0 };
        let pad = if w - nav >= 700.0 { 57.0 } else { 14.0 };
        let n = self.st.store.countdowns().len();
        let slots = self.st.slots(n, nav + pad, w - nav - pad * 2.0);
        let Some(s0) = slots.first() else { return };
        let (cx, cy) = (m.0 - d.grab.0 + s0.w / 2.0, m.1 - d.grab.1 + s0.h / 2.0 - (CAPTION + 22.0) + self.st.scroll);
        let dist = |s: &R| (s.cx() - cx).hypot(s.cy() - cy);
        let to = (0..n).min_by(|&a, &b| dist(&slots[a]).total_cmp(&dist(&slots[b]))).unwrap_or(0);
        self.st.drag.as_mut().unwrap().to = to;
    }
    fn press(&mut self, l: LPARAM) {
        let (x, y) = xy(l);
        self.moved(x, y);
        self.focus = None;
        let hit = self.main.at(x, y).cloned();
        if self.st.num_edit.is_some() && !matches!(&hit, Some(Act::SetNum(k)) if self.st.num_edit.as_ref().unwrap().0 == *k) {
            self.commit_num();
        }
        self.main.down = hit.clone();
        let main = self.main.hwnd as isize;
        let edit = !self.edit.is_null();
        self.op(move || unsafe {
            SetCapture(main as _);
            if edit {
                SetFocus(main as _);
            }
        });
        if let Some(Act::Card(id)) = hit {
            if let Some(h) = self.main.hits.iter().find(|h| h.act == Act::Card(id)) {
                let (m, s) = (self.st.mouse, self.main.s);
                let to = self.st.store.countdowns().iter().position(|&i| i == id).unwrap_or(0);
                // 卡片可能有一部分滚出了可视区，用排布位置而不是可点区域算偏移
                let top = h.r.t as f32 / s;
                let grab = (m.0 - h.r.l as f32 / s, if top <= CAPTION + 0.5 { m.1 - self.card_top(to).unwrap_or(top) } else { m.1 - top });
                self.st.drag = Some(Drag { id, grab, start: m, to, live: false });
            }
        }
    }
    fn card_top(&self, i: usize) -> Option<f32> {
        let (w, n) = (self.main.w as f32 / self.main.s, self.st.store.countdowns().len());
        let nav = if w >= pages::WIDE { pages::NAV_W } else if w >= 641.0 { 48.0 } else { 0.0 };
        let pad = if w - nav >= 700.0 { 57.0 } else { 14.0 };
        self.st.slots(n, nav + pad, w - nav - pad * 2.0).get(i).map(|s| s.y + CAPTION + 22.0 - self.st.scroll)
    }
    fn release(&mut self, l: LPARAM) {
        let (x, y) = xy(l);
        let down = self.main.down.take();
        let drag = self.st.drag.take();
        self.op(|| unsafe {
            ReleaseCapture();
        });
        if let Some(d) = drag.filter(|d| d.live) {
            let _ = self.st.store.move_countdown(d.id, d.to);
            return;
        }
        if let Some(a) = down.filter(|a| self.main.at(x, y) == Some(a)) {
            self.act(a);
        }
    }
    fn context(&mut self, l: LPARAM) {
        let (x, y) = xy(l);
        let Some(Act::Card(id)) = self.main.at(x, y).cloned() else { return };
        let s = self.main.s;
        self.st.fly = Some(Fly {
            at: r(x as f32 / s, y as f32 / s, 150.0, 0.0),
            items: vec![("编辑".into(), Act::Card(id), false), ("移到最前".into(), Act::MoveTop(id), false), ("删除".into(), Act::Delete(id), false)],
            scroll: 0.0,
        });
    }
    fn wheel(&mut self, n: f32) {
        if let Some(f) = &mut self.st.fly {
            let h = (f.items.len() as f32 * 34.0 + 8.0).min(self.main.h as f32 / self.main.s - 60.0).min(320.0);
            f.scroll = (f.scroll - n * 68.0).clamp(0.0, (f.items.len() as f32 * 34.0 + 8.0 - h).max(0.0));
        } else if self.st.dlg.is_some() {
            if let Some(Act::DlgNum(i) | Act::DlgStep(i, _)) = self.main.hover {
                self.st.step_num(i, n.signum() as i32);
            } else {
                let total = self.st.city_results().len() as f32 * 36.0;
                let d = self.st.dlg.as_mut().unwrap();
                if d.kind == DlgKind::City {
                    d.scroll = (d.scroll - n * 72.0).clamp(0.0, (total - 252.0).max(0.0));
                }
            }
        } else if self.st.compact.is_none() && self.st.expanded.is_none() {
            let max = (self.st.content_h - self.st.view_h).max(0.0);
            self.st.scroll = (self.st.scroll - n * 90.0).clamp(0.0, max);
            self.drag_target();
        }
    }

    // ---------- 键盘 ----------

    fn key(&mut self, k: u16) {
        match k {
            VK_ESCAPE => {
                if self.st.drag.take().is_some() || self.st.fly.take().is_some() || self.st.num_edit.take().is_some() {
                } else if self.st.dlg.is_some() {
                    self.st.dlg = None;
                } else if self.st.expanded.is_some() || self.st.compact.is_some() {
                    self.act(Act::Leave);
                } else {
                    self.st.edit_mode = false;
                }
                self.focus = None;
            }
            VK_TAB => {
                let back = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
                // 只在最上层（对话框或弹出菜单）里循环
                let base = self.main.hits.iter().rposition(|h| matches!(h.act, Act::Block | Act::Dismiss) && h.r.l == 0 && h.r.t == 0).map_or(0, |i| i + 1);
                let list: Vec<&Act> = self.main.hits[base..].iter().filter(|h| h.tab).map(|h| &h.act).collect();
                if list.is_empty() {
                    return;
                }
                let at = self.focus.as_ref().and_then(|f| list.iter().position(|a| *a == f));
                let n = list.len();
                let i = match at {
                    None => if back { n - 1 } else { 0 },
                    Some(i) => (i + if back { n - 1 } else { 1 }) % n,
                };
                let a = list[i].clone();
                if let Act::DlgNum(i) = a {
                    self.st.leave_num();
                    self.st.dlg.as_mut().unwrap().cur = i;
                }
                self.focus = Some(a);
                let main = self.main.hwnd as isize;
                self.op(move || unsafe {
                    SetFocus(main as _);
                });
            }
            VK_RETURN | VK_SPACE => {
                if self.st.num_edit.is_some() {
                    self.commit_num();
                } else if let Some(a) = self.focus.clone() {
                    self.act(a);
                } else if self.st.dlg.is_some() && k == VK_RETURN {
                    self.st.save_dlg();
                } else if self.st.page == Page::Stopwatch && k == VK_SPACE {
                    self.act(Act::SwToggle);
                }
            }
            VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT if self.st.dlg.as_ref().is_some_and(|d| !d.nums.is_empty()) => {
                let (cur, n) = self.st.dlg.as_ref().map(|d| (d.cur, d.nums.len())).unwrap();
                match k {
                    VK_UP => self.st.step_num(cur, 1),
                    VK_DOWN => self.st.step_num(cur, -1),
                    _ => {
                        self.st.leave_num();
                        self.st.dlg.as_mut().unwrap().cur = if k == VK_LEFT { cur.saturating_sub(1) } else { (cur + 1).min(n - 1) };
                    }
                }
            }
            VK_UP | VK_DOWN if ctrl() => {
                if let Some(Act::Card(id)) = self.focus {
                    let v = self.st.store.countdowns();
                    if let Some(i) = v.iter().position(|&x| x == id) {
                        let to = if k == VK_UP { i.saturating_sub(1) } else { i + 1 };
                        let _ = self.st.store.move_countdown(id, to);
                    }
                }
            }
            VK_UP => self.wheel(0.7),
            VK_DOWN => self.wheel(-0.7),
            VK_PRIOR => self.wheel(5.0),
            VK_NEXT => self.wheel(-5.0),
            VK_BACK => {
                if let Some((_, s)) = &mut self.st.num_edit {
                    s.pop();
                } else if let Some(d) = &mut self.st.dlg {
                    if let Some(v) = d.nums.get_mut(d.cur) {
                        *v /= 10;
                        d.typed = 1;
                    }
                }
            }
            _ if ctrl() && self.st.dlg.is_none() && (0x31..=0x36).contains(&k) => {
                self.act(Act::Nav([Page::Focus, Page::Countdown, Page::Alarm, Page::Stopwatch, Page::World, Page::Settings][(k - 0x31) as usize]));
            }
            _ => {}
        }
    }
    fn char(&mut self, c: u32) {
        let Some(d) = char::from_u32(c).and_then(|c| c.to_digit(10)) else { return };
        if let Some((_, s)) = &mut self.st.num_edit {
            if s.len() < 4 {
                s.push((b'0' + d as u8) as char);
            }
        } else if self.st.dlg.as_ref().is_some_and(|d| !d.nums.is_empty()) {
            self.st.type_digit(d);
        }
    }
    /// 结束设置页里的数字输入；超出范围时提示并保留原值
    fn commit_num(&mut self) {
        let Some((k, s)) = self.st.num_edit.take() else { return };
        let Ok(v) = s.parse::<i64>() else { return };
        self.set(k, json!(v));
    }
    fn set(&mut self, k: &str, v: Value) {
        if k == "focus_total" {
            match v.as_i64() {
                Some(n @ 1..=1440) => self.st.store.d.focus.total_min = n,
                _ => self.st.say("专注时长应在 1 到 1440 分钟之间"),
            }
        } else if let Err(e) = api::set_setting(&mut self.st.store.d.settings, k, &v) {
            // 把内部字段名换成界面上的说法
            self.st.say(match k { "max_hours" => "最大时长可填 1 到 9999 小时".into(), _ => e.replace(k, "这一项") });
        }
        self.st.store.dirty = true;
    }

    // ---------- 动作 ----------

    fn act(&mut self, a: Act) {
        let now = self.st.now;
        let was_fly = self.st.fly.take().is_some();
        let list = self.st.store.d.settings.clone();
        let anchor = |app: &App, a: &Act| {
            let s = app.main.s;
            app.main.hits.iter().rev().find(|h| &h.act == a).map_or(R::default(), |h| {
                r(h.r.l as f32 / s, h.r.t as f32 / s, (h.r.r - h.r.l) as f32 / s, (h.r.b - h.r.t) as f32 / s)
            })
        };
        let res: Res<()> = match a.clone() {
            Act::Block => Ok(()),
            Act::Dismiss => {
                if !was_fly {
                    self.st.nav_open = false;
                }
                Ok(())
            }
            Act::Nav(p) => {
                if self.st.page != p {
                    (self.st.page, self.st.scroll, self.st.edit_mode) = (p, 0.0, false);
                }
                self.st.nav_open = false;
                self.st.dlg = None;
                self.main.hover = None;
                Ok(())
            }
            Act::NavToggle => { self.st.nav_open = !self.st.nav_open; Ok(()) }
            Act::WinMin => { let h = self.main.hwnd as isize; self.op(move || unsafe { ShowWindow(h as _, SW_MINIMIZE); }); Ok(()) }
            Act::WinMax => {
                let (h, max) = (self.main.hwnd as isize, self.st.maximized);
                self.op(move || unsafe { ShowWindow(h as _, if max { SW_RESTORE } else { SW_MAXIMIZE }); });
                Ok(())
            }
            Act::WinClose => { let h = self.main.hwnd as isize; self.op(move || unsafe { PostMessageW(h as _, WM_CLOSE, 0, 0); }); Ok(()) }

            Act::EditMode => { self.st.edit_mode = !self.st.edit_mode; Ok(()) }
            Act::View(v) => { self.set("countdown_view", json!(v)); self.st.scroll = 0.0; Ok(()) }
            Act::AddTimer => { self.st.open_dlg(DlgKind::Timer(None)); Ok(()) }
            Act::AddDeadline => { self.st.open_dlg(DlgKind::Deadline(None)); Ok(()) }
            Act::Card(i) => {
                match self.st.store.task(i) {
                    None => self.st.open_dlg(DlgKind::Timer(Some(i))),
                    Some(t) if t.source == LOCAL => self.st.open_dlg(DlgKind::Deadline(Some(i))),
                    // 外部任务以来源应用为准，在这里改会被下次同步覆盖
                    Some(t) => { let s = format!("这个任务来自 {}，请在那边修改", t.source); self.st.say(s) }
                }
                Ok(())
            }
            Act::MoveTop(i) => self.st.store.move_countdown(i, 0),
            Act::Toggle(i) => {
                if matches!(self.st.store.timer(i).map(|t| t.run), Some(Run::Running { .. })) { self.st.store.pause_timer(i, now) } else { self.st.store.start_timer(i, now) }
            }
            Act::Reset(i) => { self.close_ring(RingKind::Timer(i)); self.st.store.reset_timer(i) }
            Act::Done(i) => {
                self.close_ring(RingKind::Task(i));
                let done = self.st.store.task(i).is_some_and(|t| t.done);
                if !done && self.st.page == Page::Countdown {
                    self.st.say("已完成，可在专注时段页的任务列表里取消");
                }
                self.st.store.set_done(i, !done)
            }
            Act::OpenUrl(i) => {
                let u = self.st.store.task(i).map(|t| t.url.clone()).unwrap_or_default();
                if sys::link_allowed(&u) { self.op(move || sys::open(&u)); Ok(()) } else { Err("出于安全考虑，不打开这种链接".into()) }
            }
            Act::Delete(i) => {
                self.close_ring(RingKind::Timer(i));
                self.close_ring(RingKind::Task(i));
                if self.st.store.timer(i).is_some() { self.st.store.delete_timer(i) } else { self.st.store.delete_task(i) }
            }
            Act::Expand(t) => { self.st.expanded = Some(t); Ok(()) }
            Act::Compact(t) => { self.enter_compact(t); Ok(()) }
            Act::Leave => { if self.st.compact.is_some() { self.leave_compact() } else { self.st.expanded = None } Ok(()) }

            Act::FocusStep(d) => {
                let v = self.st.store.d.focus.total_min;
                // 对齐到 5 的倍数
                let n = if d > 0 { v - v % 5 + 5 } else { (v - 1) - (v - 1) % 5 };
                self.set("focus_total", json!(n.clamp(5, 1440)));
                Ok(())
            }
            Act::FocusSkip => { self.st.store.d.focus.skip_breaks ^= true; self.st.store.dirty = true; Ok(()) }
            Act::FocusStart => {
                let f = &self.st.store.d.focus;
                let (m, s, t) = (f.total_min, f.skip_breaks, f.task.filter(|&i| self.st.store.task(i).is_some_and(|t| !t.done)));
                self.st.store.start_focus(m, s, t, now)
            }
            Act::FocusToggle => self.st.store.focus_toggle(now),
            Act::FocusNext => self.st.store.next_phase(now, true),
            Act::FocusStop => self.st.store.stop_focus(now),
            Act::PickTask(i) => {
                let f = &mut self.st.store.d.focus;
                let slot = match &mut f.run { Some(r) => &mut r.task, None => &mut f.task };
                *slot = if *slot == Some(i) { None } else { Some(i) };
                self.st.store.dirty = true;
                Ok(())
            }
            Act::AddTask => { self.st.open_dlg(DlgKind::Task); Ok(()) }
            Act::EditGoal => { self.st.open_dlg(DlgKind::Goal); Ok(()) }

            Act::AddAlarm => { self.st.open_dlg(DlgKind::Alarm(None)); Ok(()) }
            Act::AlarmCard(i) => { self.st.open_dlg(DlgKind::Alarm(Some(i))); Ok(()) }
            Act::AlarmToggle(i) => { let on = self.st.store.alarm(i).is_ok_and(|a| a.enabled); self.st.store.enable_alarm(i, !on, now) }
            Act::AlarmDelete(i) => { self.close_ring(RingKind::Alarm(i)); self.st.store.delete_alarm(i) }

            Act::SwToggle => { self.st.store.sw_toggle(now); Ok(()) }
            Act::SwLap => { self.st.store.sw_lap(now); Ok(()) }
            Act::SwReset => { self.st.store.sw_reset(); Ok(()) }
            Act::SwCopy => {
                let mut prev = 0;
                let t = |ms: i64| format!("{}.{:02}", clockcola::core::time::hms(ms / SEC * SEC), ms % 1000 / 10);
                let s: String = self.st.store.d.stopwatch.laps.iter().enumerate().map(|(i, &x)| {
                    let l = format!("{}\t{}\t{}\r\n", i + 1, t(x - prev), t(x));
                    prev = x;
                    l
                }).collect();
                self.copy(format!("计次\t用时\t总计\r\n{s}"));
                Ok(())
            }

            Act::AddCity => { self.st.open_dlg(DlgKind::City); Ok(()) }
            Act::PickCity(k) => { self.st.add_city(k); self.st.dlg = None; Ok(()) }
            Act::CityDelete(i) => { self.st.store.d.cities.remove(i); self.st.store.dirty = true; Ok(()) }
            Act::Compare => { self.st.compare ^= true; self.st.scroll = 0.0; Ok(()) }

            Act::SetFlag("api") => { self.st.store.d.settings.api ^= true; self.st.store.dirty = true; Ok(()) }
            Act::SetFlag(k) => { self.set(k, json!(!self.st.store.d.settings.close_to_tray)); Ok(()) }
            Act::SetStep(k, d) => {
                self.commit_num();
                let v = serde_json::to_value(&self.st.store.d.settings).unwrap()[k].as_i64().unwrap_or(0);
                // 大步长时对齐到整数倍；到边界就停在边界
                let n = if d.abs() > 1 { if d > 0 { v - v % d + d } else { let b = -d; (v - 1).max(0) / b * b } } else { v + d };
                let lo = if k == "long_break_every" { 0 } else if k == "goal_min" { 5 } else { 1 };
                if n >= lo {
                    self.set(k, json!(n));
                } else if v > lo {
                    self.set(k, json!(lo));
                }
                Ok(())
            }
            Act::SetNum(k) => {
                if self.st.num_edit.is_none() {
                    self.st.num_edit = Some((k, String::new()));
                }
                Ok(())
            }
            Act::SetMenu(k) => {
                let items: Vec<(&'static str, &'static str)> = match k {
                    "theme" => vec![("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")],
                    "countdown_view" => vec![("list", "列表"), ("grid", "卡片")],
                    _ => SOUNDS.to_vec(),
                };
                let cur = match k { "theme" => &list.theme, "countdown_view" => &list.countdown_view, "timer_sound" => &list.timer_sound, "focus_sound" => &list.focus_sound, _ => &list.break_sound };
                self.st.fly = Some(Fly { at: anchor(self, &a), items: items.iter().map(|i| (i.1.into(), Act::SetPick(k, i.0), cur == i.0)).collect(), scroll: 0.0 });
                Ok(())
            }
            Act::SetPick(k, v) => {
                self.set(k, json!(v));
                if k == "theme" { self.load_theme() }
                if k.ends_with("sound") { self.preview(v) }
                Ok(())
            }
            Act::Autostart => {
                let on = !self.st.autostart;
                if sys::set_autostart(on) { self.st.autostart = on; Ok(()) } else { Err("没能修改开机启动项".into()) }
            }
            Act::OpenData => { let d = ipc::data_dir().display().to_string(); self.op(move || sys::open(&d)); Ok(()) }
            Act::CopyMcp => {
                let exe = std::env::current_exe().unwrap_or_default().with_file_name("cola.exe");
                let j = json!({"mcpServers": {"clockcola": {"command": exe.display().to_string(), "args": ["mcp"]}}});
                self.copy(serde_json::to_string_pretty(&j).unwrap());
                Ok(())
            }

            Act::DlgNum(i) => { self.st.leave_num(); if let Some(d) = &mut self.st.dlg { d.cur = i } Ok(()) }
            Act::DlgStep(i, n) => { self.st.step_num(i, n); Ok(()) }
            Act::DlgDay(b) => { if let Some(d) = &mut self.st.dlg { if d.repeat { d.days ^= 1 << b } else { (d.repeat, d.days) = (true, 1 << b) } } Ok(()) }
            Act::DlgRepeat => { if let Some(d) = &mut self.st.dlg { d.repeat ^= true } Ok(()) }
            Act::DlgSound => {
                let cur = self.st.dlg.as_ref().map(|d| d.sound.clone()).unwrap_or_default();
                self.st.fly = Some(Fly { at: anchor(self, &a), items: SOUNDS.iter().map(|s| (s.1.into(), Act::DlgPickSound(s.0), cur == s.0)).collect(), scroll: 0.0 });
                Ok(())
            }
            Act::DlgSnooze => {
                let cur = self.st.dlg.as_ref().map_or(0, |d| d.snooze);
                self.st.fly = Some(Fly { at: anchor(self, &a), items: [0, 5, 10, 20, 30, 60].iter().map(|&m| (pages::snooze_label(m), Act::DlgPickSnooze(m), cur == m)).collect(), scroll: 0.0 });
                Ok(())
            }
            Act::DlgPickSound(s) => { if let Some(d) = &mut self.st.dlg { d.sound = s.into() } self.preview(s); Ok(()) }
            Act::DlgPickSnooze(m) => { if let Some(d) = &mut self.st.dlg { d.snooze = m } Ok(()) }
            Act::DlgOk => { self.st.save_dlg(); Ok(()) }
            Act::DlgCancel => { self.st.dlg = None; Ok(()) }

            Act::RingClose(i) => { if i < self.st.rings.len() { self.st.rings.remove(i); } Ok(()) }
            Act::RingSnooze(i) => {
                if i < self.st.rings.len() {
                    if let RingKind::Alarm(id) = self.st.rings.remove(i).ring.kind { let _ = self.st.store.snooze_alarm(id, now); }
                }
                Ok(())
            }
        };
        if let Err(e) = res {
            self.st.say(e);
        }
        if self.st.dlg.is_some() {
            self.focus = None;
        }
    }
    fn copy(&mut self, s: String) {
        let h = self.main.hwnd as isize;
        self.op(move || {
            let ok = sys::copy_text(h as _, &s);
            with(|a| {
                a.st.say(if ok { "已复制到剪贴板" } else { "剪贴板正被其他程序占用，请再试一次" });
                a.after();
            });
        });
    }
    fn preview(&mut self, s: &str) {
        if self.st.rings.is_empty() {
            sys::play(s, false);
        }
    }
    fn close_ring(&mut self, k: RingKind) {
        self.st.rings.retain(|r| r.ring.kind != k);
    }

    // ---------- 外部命令 ----------

    fn remote(&mut self, m: &str, p: &Value) -> Result<Value, String> {
        if m == "app.pipe_failed" {
            self.st.api_err = format!("接口启动失败：{}", p.as_str().unwrap_or(""));
            return Ok(Value::Null);
        }
        if !self.st.store.d.settings.api {
            return Err("接口已在 ClockCola 的设置里关闭".into());
        }
        self.tick();
        match m {
            "app.info" => Ok(json!({"name": "ClockCola", "version": env!("CARGO_PKG_VERSION"), "api": 1, "pid": std::process::id(), "data_dir": ipc::data_dir()})),
            "app.show" => {
                if let Some(s) = p.get("page") {
                    let i = ["focus", "countdown", "alarm", "stopwatch", "world", "settings"].iter().position(|x| s == x)
                        .ok_or("page 只能是 focus、countdown、alarm、stopwatch、world、settings")?;
                    self.act(Act::Nav([Page::Focus, Page::Countdown, Page::Alarm, Page::Stopwatch, Page::World, Page::Settings][i]));
                }
                self.show();
                Ok(json!({"shown": true}))
            }
            // 真正的退出由连接线程在写完回复之后发起
            "app.quit" => Ok(json!({"quit": true})),
            "ring.list" => Ok(self.st.rings.iter().map(|r| json!({"title": r.ring.title, "body": r.ring.body, "can_snooze": r.ring.snooze_min > 0})).collect()),
            "ring.dismiss" => {
                let n = self.st.rings.len();
                self.st.rings.clear();
                Ok(json!({"dismissed": n}))
            }
            "events.subscribe" => Ok(Value::Null),
            _ => {
                let r = api::call(&mut self.st.store, m, p, self.st.now);
                if m == "settings.set" {
                    self.load_theme();
                }
                r
            }
        }
    }

    // ---------- 提醒弹窗与铃声 ----------

    fn update_sound(&mut self) {
        let now = self.st.now;
        let want = self.st.rings.iter().rev().find(|r| r.ring.sticky && !r.ring.sound.is_empty() && r.quiet > now).map(|r| r.ring.sound.clone());
        if want != self.playing {
            sys::play(want.as_deref().unwrap_or(""), true);
            self.playing = want;
        }
    }
    fn update_popup(&mut self) {
        let n = self.st.rings.len().min(pages::RING_MAX);
        if n == 0 {
            if !self.pop.hwnd.is_null() {
                let h = std::mem::replace(&mut self.pop, View::new()).hwnd as isize;
                self.op(move || unsafe {
                    DestroyWindow(h as _);
                });
                if !self.visible {
                    self.ren.release();
                }
            }
            return;
        }
        if self.pop.hwnd.is_null() {
            if std::mem::replace(&mut self.pop_pending, true) {
                return;
            }
            self.op(move || unsafe {
                let class = wide(&format!("{}.popup", ipc::instance()));
                let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), wide("ClockCola 提醒").as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null());
                let round = 2u32; // DWMWCP_ROUND
                DwmSetWindowAttribute(h, 33, &round as *const _ as _, 4);
                with(|a| {
                    a.pop.hwnd = h;
                    a.pop_pending = false;
                    a.update_popup();
                });
            });
            return;
        }
        self.pop.measure();
        let s = self.pop.s;
        let (w, h) = ((pages::RING_W * s) as i32, (pages::RING_H * n as f32 * s) as i32);
        if (self.pop.w, self.pop.h) != (w, h) {
            let hw = self.pop.hwnd as isize;
            (self.pop.w, self.pop.h) = (w, h);
            self.op(move || unsafe {
                let mut wa: RECT = zeroed();
                SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as _, 0);
                let gap = (12.0 * s) as i32;
                SetWindowPos(hw as _, HWND_TOPMOST, wa.right - w - gap, wa.bottom - h - gap, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                InvalidateRect(hw as _, null(), 0);
            });
        }
        let v = &self.pop;
        let mut ui = Ui {
            ren: &mut self.ren, th: &self.th, s, w: w as f32 / s, h: h as f32 / s, items: vec![], hits: vec![],
            clip: RectI { l: 0, t: 0, r: w, b: h }, hover: v.hover.clone(), down: v.down.clone(), focus: None, edit: None,
        };
        pages::ring_popup(&self.st, &mut ui);
        let (items, hits) = (ui.items, ui.hits);
        self.pop.swap(items, hits);
    }
    fn pop_message(&mut self, m: u32, l: LPARAM) -> Option<LRESULT> {
        let (x, y) = xy(l);
        match m {
            WM_ERASEBKGND => return Some(1),
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            WM_PAINT => unsafe {
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(self.pop.hwnd, &mut ps);
                let d = ps.rcPaint;
                self.ren.paint(dc, RectI { l: d.left, t: d.top, r: d.right, b: d.bottom }, self.th.dlg, &self.pop.items);
                EndPaint(self.pop.hwnd, &ps);
                return Some(0);
            },
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.pop.hwnd, dwHoverTime: 0 };
                unsafe { TrackMouseEvent(&mut t) };
                self.pop.hover = self.pop.at(x, y).cloned();
            }
            WM_MOUSELEAVE => self.pop.hover = None,
            WM_LBUTTONDOWN => self.pop.down = self.pop.at(x, y).cloned(),
            WM_LBUTTONUP => {
                if let Some(a) = self.pop.down.take().filter(|a| self.pop.at(x, y) == Some(a)) {
                    self.act(a);
                }
            }
            _ => return None,
        }
        self.after();
        Some(0)
    }

    // ---------- 窗口、托盘、主题 ----------

    fn load_theme(&mut self) {
        let dark = match self.st.store.d.settings.theme.as_str() { "light" => false, "dark" => true, _ => sys::system_dark() };
        let th = Theme::new(dark, sys::accent());
        if th == self.th && !self.edit_brush.is_null() {
            return;
        }
        self.th = th;
        unsafe { DeleteObject(self.edit_brush) };
        self.edit_brush = null_mut();
        let h = self.main.hwnd as isize;
        self.op(move || unsafe {
            let v = dark as i32;
            DwmSetWindowAttribute(h as _, 20, &v as *const _ as _, 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
            InvalidateRect(h as _, null(), 0);
        });
    }
    fn remember_place(&mut self) {
        if self.st.compact.is_some() {
            return;
        }
        unsafe {
            let mut p: WINDOWPLACEMENT = zeroed();
            p.length = size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(self.main.hwnd, &mut p) != 0 {
                let q = p.rcNormalPosition;
                self.st.store.d.window = Some((q.left, q.top, q.right - q.left, q.bottom - q.top, self.st.maximized));
                self.st.store.dirty = true;
            }
        }
    }
    fn show(&mut self) {
        let h = self.main.hwnd as isize;
        let max = !self.visible && self.st.maximized;
        self.op(move || unsafe {
            ShowWindow(h as _, if max { SW_SHOWMAXIMIZED } else if IsIconic(h as _) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(h as _);
        });
    }
    fn hide(&mut self) {
        if self.st.compact.is_some() {
            self.leave_compact();
        }
        self.remember_place();
        self.st.dlg = None;
        self.st.fly = None;
        let h = self.main.hwnd as isize;
        self.op(move || unsafe {
            ShowWindow(h as _, SW_HIDE);
        });
    }
    fn exit(&mut self) {
        self.remember_place();
        let _ = self.st.store.save();
        server::CLOSING.store(true, Ordering::Release);
        self.tray(NIM_DELETE);
        // 直接结束进程，窗口、管道和单实例锁一起消失；先关窗口再慢慢收尾的话，
        // 中间这段时间里来的命令和新启动的进程会碰上一个半死的实例
        self.op(|| unsafe { ExitProcess(0) });
    }
    fn enter_compact(&mut self, t: Target) {
        self.remember_place();
        self.st.expanded = None;
        self.st.compact = Some(t);
        unsafe {
            let mut p: WINDOWPLACEMENT = zeroed();
            p.length = size_of::<WINDOWPLACEMENT>() as u32;
            GetWindowPlacement(self.main.hwnd, &mut p);
            self.place = Some(p);
        }
        let (h, s) = (self.main.hwnd as isize, self.main.s);
        self.op(move || unsafe {
            if IsZoomed(h as _) != 0 {
                ShowWindow(h as _, SW_RESTORE);
            }
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(MonitorFromWindow(h as _, MONITOR_DEFAULTTONEAREST), &mut mi);
            let (w, hh) = ((290.0 * s) as i32, (180.0 * s) as i32);
            let gap = (16.0 * s) as i32;
            SetWindowPos(h as _, HWND_TOPMOST, mi.rcWork.right - w - gap, mi.rcWork.top + gap, w, hh, SWP_NOACTIVATE);
        });
    }
    fn leave_compact(&mut self) {
        self.st.compact = None;
        let Some(p) = self.place.take() else { return };
        let h = self.main.hwnd as isize;
        self.op(move || unsafe {
            SetWindowPos(h as _, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if IsWindowVisible(h as _) != 0 {
                set_place(h as _, &p);
            }
        });
    }
    fn tray(&mut self, what: NOTIFY_ICON_MESSAGE) {
        unsafe {
            let mut n: NOTIFYICONDATAW = zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.main.hwnd;
            n.uID = 1;
            n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            n.uCallbackMessage = WM_TRAY;
            if what == NIM_ADD {
                let px = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
                n.hIcon = LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, px, px, LR_SHARED);
            } else {
                n.uFlags = NIF_TIP;
            }
            let tip = if self.tip.is_empty() { "ClockCola" } else { &self.tip };
            for (d, c) in n.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
                *d = c;
            }
            Shell_NotifyIconW(what, &n);
        }
    }
    /// 托盘提示写到点时刻而不是剩余时间，这样隐藏时不必每秒醒来更新
    fn update_tip(&mut self) {
        let st = &self.st.store;
        let mut v: Vec<(i64, String)> = st.d.timers.iter().filter_map(|t| if let Run::Running { end_at } = t.run { Some((end_at, t.name.clone())) } else { None }).collect();
        v.extend(st.d.focus.run.iter().filter_map(|f| if let Run::Running { end_at } = f.run { Some((end_at, "专注时段".to_string())) } else { None }));
        v.extend(st.d.alarms.iter().filter_map(|a| a.snooze.or(a.next.filter(|_| a.enabled)).map(|t| (t, a.name.clone()))));
        v.sort();
        let mut tip = "ClockCola".to_string();
        for (t, n) in v.iter().take(3) {
            let c = local(*t, None);
            let n: String = n.chars().take(16).collect();
            tip += &format!("\n{:02}:{:02} {n}", c.h, c.mi);
        }
        if tip != self.tip {
            self.tip = tip;
            self.tray(NIM_MODIFY);
        }
    }
    fn tray_menu(&mut self) {
        let (h, ringing) = (self.main.hwnd as isize, !self.st.rings.is_empty());
        self.op(move || unsafe {
            let m = CreatePopupMenu();
            AppendMenuW(m, MF_STRING, 1, wide("打开 ClockCola").as_ptr());
            if ringing {
                AppendMenuW(m, MF_STRING, 2, wide("关闭提醒").as_ptr());
            }
            AppendMenuW(m, MF_SEPARATOR, 0, null());
            AppendMenuW(m, MF_STRING, 3, wide("退出").as_ptr());
            let mut p: POINT = zeroed();
            GetCursorPos(&mut p);
            SetForegroundWindow(h as _);
            let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h as _, null());
            DestroyMenu(m);
            with(|a| {
                match c {
                    1 => a.show(),
                    2 => a.st.rings.clear(),
                    3 => return a.exit(),
                    _ => return,
                }
                a.after();
            });
        });
    }
}
