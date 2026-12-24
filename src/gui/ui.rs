//! 界面构建工具：主题、可点区域、常用控件。
//! 每次状态变化都重新执行一遍页面函数，生成图元清单和可点区域清单，没有常驻的控件对象。
use super::paint::*;
use clockcola::core::model::Id;

/// 逻辑像素（96 DPI）矩形
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn inset(&self, d: f32) -> R {
        r(self.x + d, self.y + d, self.w - d * 2.0, self.h - d * 2.0)
    }
    /// 以 (cx, cy) 为中心
    pub fn mid(cx: f32, cy: f32, w: f32, h: f32) -> R {
        r(cx - w / 2.0, cy - h / 2.0, w, h)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Focus,
    Countdown,
    Alarm,
    Stopwatch,
    World,
    Settings,
}
/// 可以放大显示或做成置顶小窗的内容
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Countdown(Id),
    Stopwatch,
    Focus,
}
/// 用户能触发的全部动作。同时用作控件的身份：悬停、按下、键盘焦点都靠它比较。
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    /// 挡住下层，本身不做事
    Block,
    /// 点空白处关闭弹出菜单或导航栏
    Dismiss,
    Nav(Page),
    NavToggle,
    WinMin,
    WinMax,
    WinClose,

    EditMode,
    View(&'static str),
    AddTimer,
    AddDeadline,
    Card(Id),
    MoveTop(Id),
    Toggle(Id),
    Reset(Id),
    Done(Id),
    OpenUrl(Id),
    Delete(Id),
    Expand(Target),
    Compact(Target),
    Leave,

    FocusStep(i64),
    FocusSkip,
    FocusStart,
    FocusToggle,
    FocusNext,
    FocusStop,
    PickTask(Id),
    AddTask,

    AddAlarm,
    AlarmCard(Id),
    AlarmToggle(Id),
    AlarmDelete(Id),

    SwToggle,
    SwLap,
    SwReset,
    SwCopy,

    AddCity,
    PickCity(&'static str),
    CityDelete(usize),
    Compare,

    EditGoal,
    /// 设置项：开关、加减、下拉、直接输入数字、选定值
    SetFlag(&'static str),
    SetStep(&'static str, i64),
    SetMenu(&'static str),
    SetNum(&'static str),
    SetPick(&'static str, &'static str),
    Autostart,
    OpenData,
    CopyMcp,

    DlgNum(usize),
    DlgStep(usize, i32),
    DlgDay(u8),
    DlgRepeat,
    DlgSound,
    DlgSnooze,
    DlgPickSound(&'static str),
    DlgPickSnooze(u32),
    DlgOk,
    DlgCancel,

    RingClose(usize),
    RingSnooze(usize),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub dark: bool,
    pub nav: Color,
    pub bg: Color,
    pub card: Color,
    pub card_hot: Color,
    pub line: Color,
    pub ctl: Color,
    pub ctl_hot: Color,
    pub track: Color,
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    pub accent: Color,
    pub accent_hot: Color,
    pub on_accent: Color,
    pub ring: Color,
    pub dlg: Color,
    pub danger: Color,
    pub map: [Color; 4],
}
pub fn lerp(a: Color, b: Color, t: f32) -> Color {
    let f = |s: u32| ((a >> s & 255) as f32 * (1.0 - t) + (b >> s & 255) as f32 * t) as u32;
    0xff000000 | f(16) << 16 | f(8) << 8 | f(0)
}
impl Theme {
    /// `pal`：Windows 强调色的 (浅色 2, 浅色 1, 基准色, 深色 1)
    pub fn new(dark: bool, pal: [Color; 4]) -> Theme {
        if dark {
            Theme {
                dark, nav: 0xff202020, bg: 0xff272727, card: 0xff323232, card_hot: 0xff383838, line: 0xff3d3d3d,
                ctl: 0xff3c3c3c, ctl_hot: 0xff454545, track: 0xff3d3d3d, t1: 0xffffffff, t2: 0xffcfcfcf, t3: 0xff9a9a9a,
                accent: pal[0], accent_hot: lerp(pal[0], 0xff272727, 0.12), on_accent: 0xff000000, ring: pal[1],
                dlg: 0xff202020, danger: 0xffff99a4, map: [0xff686868, 0xff525252, 0xff272727, 0xff1d1d1d],
            }
        } else {
            Theme {
                dark, nav: 0xfff3f3f3, bg: 0xfff9f9f9, card: 0xffffffff, card_hot: 0xfff6f6f6, line: 0xffe5e5e5,
                ctl: 0xfff3f3f3, ctl_hot: 0xffe9e9e9, track: 0xffe9e9e9, t1: 0xff1b1b1b, t2: 0xff4f4f4f, t3: 0xff767676,
                accent: pal[3], accent_hot: lerp(pal[3], 0xffffffff, 0.12), on_accent: 0xffffffff, ring: pal[2],
                dlg: 0xfffbfbfb, danger: 0xffc42b1c, map: [0xffb4b4b4, 0xff8c8c8c, 0xfff9f9f9, 0xffdedede],
            }
        }
    }
}

pub struct Hit {
    pub r: RectI,
    pub act: Act,
    /// 可用 Tab 键到达
    pub tab: bool,
}

pub struct Ui<'a> {
    pub ren: &'a mut Renderer,
    pub th: &'a Theme,
    /// 物理像素 / 逻辑像素
    pub s: f32,
    pub w: f32,
    pub h: f32,
    pub items: Vec<Item>,
    pub hits: Vec<Hit>,
    pub clip: RectI,
    pub hover: Option<Act>,
    pub down: Option<Act>,
    /// 键盘焦点；None 表示不显示焦点框
    pub focus: Option<Act>,
    /// 文本框应放的位置（系统 EDIT 控件覆盖在这里，以支持输入法）
    pub edit: Option<R>,
}

// 图标（Segoe Fluent Icons）
pub const I_PLAY: &str = "\u{F5B0}";
pub const I_PAUSE: &str = "\u{F8AE}";
pub const I_RESET: &str = "\u{E777}";
pub const I_EXPAND: &str = "\u{E740}";
pub const I_SHRINK: &str = "\u{E73F}";
pub const I_MINI: &str = "\u{EE49}";
pub const I_UNMINI: &str = "\u{EE47}";
pub const I_EDIT: &str = "\u{E70F}";
pub const I_ADD: &str = "\u{E710}";
pub const I_DEL: &str = "\u{E74D}";
pub const I_GEAR: &str = "\u{E713}";
pub const I_UP: &str = "\u{E70E}";
pub const I_DOWN: &str = "\u{E70D}";
pub const I_BELL: &str = "\u{EA8F}";
pub const I_WATCH: &str = "\u{E916}";
pub const I_WORLD: &str = "\u{E909}";
pub const I_FLAG: &str = "\u{EB4B}";
pub const I_SAVE: &str = "\u{E74E}";
pub const I_X: &str = "\u{E711}";
pub const I_LIST: &str = "\u{E8FD}";
pub const I_GRID: &str = "\u{F0E2}";
pub const I_MOON: &str = "\u{E708}";
pub const I_SUN: &str = "\u{E706}";
pub const I_CHECK: &str = "\u{E73E}";
pub const I_LINK: &str = "\u{E8A7}";
pub const I_CAL: &str = "\u{E787}";
pub const I_NAME: &str = "\u{E932}";
pub const I_NOTE: &str = "\u{EC4F}";
pub const I_SNOOZE: &str = "\u{F2A8}";
pub const I_NEXT: &str = "\u{E893}";
pub const I_STOP: &str = "\u{E71A}";
pub const I_COPY: &str = "\u{E8C8}";
pub const I_COMPARE: &str = "\u{E8AB}";
pub const I_MENU: &str = "\u{E700}";

impl Ui<'_> {
    pub fn r_full(&self) -> R {
        r(0.0, 0.0, self.w, self.h)
    }
    pub fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    pub fn ri(&self, q: R) -> RectI {
        RectI { l: self.px(q.x), t: self.px(q.y), r: self.px(q.right()), b: self.px(q.bottom()) }
    }
    fn push(&mut self, bounds: RectI, shape: Shape) {
        if !bounds.and(self.clip).empty() {
            self.items.push(Item { bounds, clip: self.clip, shape });
        }
    }
    /// 对齐到物理像素，直边才清晰
    fn snap(&self, q: R) -> ([f32; 4], RectI) {
        let b = self.ri(q);
        ([b.l as f32, b.t as f32, b.r as f32, b.b as f32], b)
    }
    pub fn fill(&mut self, q: R, rad: f32, c: Color) {
        let (f, b) = self.snap(q);
        self.push(b, Shape::Fill { r: f, rad: rad * self.s, c });
    }
    pub fn stroke(&mut self, q: R, rad: f32, w: f32, c: Color) {
        let (f, b) = self.snap(q);
        let w = (w * self.s).round().max(1.0);
        self.push(b, Shape::Stroke { r: f, rad: rad * self.s, w, c });
    }
    pub fn arc(&mut self, cx: f32, cy: f32, rad: f32, w: f32, frac: f32, c: Color) {
        let s = self.s;
        let b = self.ri(R::mid(cx, cy, rad * 2.0 + w + 4.0, rad * 2.0 + w + 4.0));
        let sweep = frac.clamp(0.0, 1.0) * std::f32::consts::TAU;
        self.push(b, Shape::Arc { cx: cx * s, cy: cy * s, rad: rad * s, w: w * s, start: 0.0, sweep, c });
    }
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Color) {
        let s = self.s;
        let b = self.ri(r(x0.min(x1) - w - 1.0, y0.min(y1) - w - 1.0, (x1 - x0).abs() + w * 2.0 + 2.0, (y1 - y0).abs() + w * 2.0 + 2.0));
        self.push(b, Shape::Line { a: [x0 * s, y0 * s], b: [x1 * s, y1 * s], w: w * s, c });
    }
    fn put(&mut self, q: R, s: &str, face: Face, size: f32, c: Color, align: Align, tab: bool) {
        // 空文本不进清单：空 Vec 的指针是悬空的，DrawTextW 即使长度为 0 也可能去读
        if s.is_empty() {
            return;
        }
        let (b, px) = (self.ri(q), self.px(size));
        self.push(b, Shape::Text { s: s.into(), face, px, c, align, tab });
    }
    pub fn text(&mut self, q: R, s: &str, size: f32, c: Color, align: Align) {
        self.put(q, s, Face::Text, size, c, align, false);
    }
    pub fn bold(&mut self, q: R, s: &str, size: f32, c: Color, align: Align) {
        self.put(q, s, Face::Bold, size, c, align, false);
    }
    pub fn num(&mut self, q: R, s: &str, size: f32, c: Color, align: Align) {
        self.put(q, s, Face::Num, size, c, align, true);
    }
    pub fn thin(&mut self, q: R, s: &str, size: f32, c: Color, align: Align) {
        self.put(q, s, Face::NumThin, size, c, align, true);
    }
    pub fn icon(&mut self, q: R, code: &str, size: f32, c: Color) {
        self.put(q, code, Face::Icon, size, c, Align::Center, false);
    }
    pub fn app_icon(&mut self, x: f32, y: f32, size: f32, h: usize) {
        let (b, px) = (self.ri(r(x, y, size, size)), self.px(size));
        self.push(b, Shape::Icon { h, px });
    }
    pub fn map(&mut self, q: R, sun: [f32; 2]) {
        let (b, c) = (self.ri(q), self.th.map);
        self.push(b, Shape::Map { sun, c });
    }
    pub fn text_w(&mut self, s: &str, face: Face, size: f32) -> f32 {
        let px = self.px(size);
        self.ren.text_w(s, face, px) as f32 / self.s
    }

    /// 登记可点区域。后登记的在上层。
    pub fn hit(&mut self, q: R, act: Act) {
        self.hit_with(q, act, true, 4.0);
    }
    pub fn hit_with(&mut self, q: R, act: Act, tab: bool, rad: f32) {
        let b = self.ri(q).and(self.clip);
        if tab && self.focus.as_ref() == Some(&act) {
            let c = self.th.t1;
            self.stroke(q.inset(-2.0), rad + 2.0, 2.0, c);
        }
        if !b.empty() || tab {
            self.hits.push(Hit { r: b, act, tab });
        }
    }
    pub fn hot(&self, a: &Act) -> bool {
        self.hover.as_ref() == Some(a) && (self.down.is_none() || self.down.as_ref() == Some(a))
    }
    /// 在裁剪区内绘制
    pub fn clipped(&mut self, q: R, f: impl FnOnce(&mut Self)) {
        let old = self.clip;
        self.clip = old.and(self.ri(q));
        f(self);
        self.clip = old;
    }

    // ---------- 控件 ----------

    pub fn card(&mut self, q: R, hot: bool) {
        let (c, l) = if hot { (self.th.card_hot, self.th.line) } else { (self.th.card, self.th.line) };
        self.fill(q, 6.0, c);
        if !self.th.dark {
            self.stroke(q, 6.0, 1.0, l);
        }
    }
    /// 无底色的图标按钮
    pub fn icon_btn(&mut self, q: R, code: &str, act: Act) {
        if self.hot(&act) {
            let c = self.th.ctl_hot;
            self.fill(q, 4.0, c);
        }
        let c = self.th.t1;
        self.icon(q, code, 16.0, c);
        self.hit(q, act);
    }
    /// 圆按钮。`main` 用强调色。
    pub fn round_btn(&mut self, cx: f32, cy: f32, d: f32, code: &str, main: bool, on: bool, act: Act) {
        let q = R::mid(cx, cy, d, d);
        let th = self.th;
        let hot = on && self.hot(&act);
        let (bg, fg) = match (main, on) {
            (true, true) => (if hot { th.accent_hot } else { th.accent }, th.on_accent),
            (true, false) => (th.ctl_hot, th.t3),
            (false, true) => (if hot { th.ctl_hot } else { th.ctl }, th.t1),
            (false, false) => (th.ctl, lerp(th.ctl, th.t3, 0.5)),
        };
        self.fill(q, d / 2.0, bg);
        if !main {
            let c = lerp(th.ctl, th.t3, 0.2);
            self.stroke(q, d / 2.0, 1.0, c);
        }
        self.icon(q, code, if d > 40.0 { d * 0.36 } else if code == I_CHECK { 16.0 } else { 13.0 }, fg);
        if on {
            self.hit_with(q, act, true, d / 2.0);
        }
    }
    pub fn btn(&mut self, q: R, code: &str, label: &str, main: bool, act: Act) {
        let th = self.th;
        let hot = self.hot(&act);
        let (bg, fg) = match (main, hot) {
            (true, false) => (th.accent, th.on_accent),
            (true, true) => (th.accent_hot, th.on_accent),
            (false, false) => (th.ctl, th.t1),
            (false, true) => (th.ctl_hot, th.t1),
        };
        self.fill(q, 4.0, bg);
        if !main && !th.dark {
            self.stroke(q, 4.0, 1.0, th.line);
        }
        let w = self.text_w(label, Face::Text, 14.0);
        let iw = if code.is_empty() { 0.0 } else { 24.0 };
        let x = q.cx() - (w + iw) / 2.0;
        if iw > 0.0 {
            self.icon(r(x, q.y, 16.0, q.h), code, 14.0, fg);
        }
        self.text(r(x + iw, q.y, w + 4.0, q.h), label, 14.0, fg, Align::Left);
        self.hit(q, act);
    }
    pub fn toggle(&mut self, x: f32, cy: f32, on: bool, act: Act) {
        let q = r(x, cy - 10.0, 40.0, 20.0);
        let th = self.th;
        let hot = self.hot(&act);
        if on {
            self.fill(q, 10.0, if hot { th.accent_hot } else { th.accent });
            self.fill(R::mid(x + 30.0, cy, 12.0, 12.0), 6.0, th.on_accent);
        } else {
            self.stroke(q, 10.0, 1.0, th.t3);
            self.fill(R::mid(x + 10.0, cy, 12.0, 12.0), 6.0, if hot { th.t1 } else { th.t2 });
        }
        self.hit_with(q, act, true, 10.0);
    }
    pub fn checkbox(&mut self, x: f32, cy: f32, label: &str, on: bool, act: Act) {
        let q = r(x, cy - 10.0, 20.0, 20.0);
        let th = self.th;
        if on {
            self.fill(q, 4.0, th.accent);
            self.icon(q, I_CHECK, 13.0, th.on_accent);
        } else {
            self.stroke(q, 4.0, 1.0, th.t3);
        }
        let w = self.text_w(label, Face::Text, 14.0);
        self.text(r(x + 28.0, cy - 12.0, w + 4.0, 24.0), label, 14.0, th.t1, Align::Left);
        self.hit(r(x, cy - 14.0, w + 34.0, 28.0), act);
    }
    /// 下拉框（只画收起状态，展开由 Flyout 负责）
    pub fn combo(&mut self, q: R, label: &str, act: Act) {
        let c = if self.hot(&act) { self.th.ctl_hot } else { self.th.ctl };
        let (t1, t3, l) = (self.th.t1, self.th.t3, self.th.line);
        self.fill(q, 4.0, c);
        self.stroke(q, 4.0, 1.0, l);
        self.text(r(q.x + 12.0, q.y, q.w - 40.0, q.h), label, 14.0, t1, Align::Left);
        self.icon(r(q.right() - 28.0, q.y, 16.0, q.h), I_DOWN, 10.0, t3);
        self.hit(q, act);
    }
    /// 沙漏图标：系统图标字体里没有，用线段画
    pub fn hourglass(&mut self, cx: f32, cy: f32, c: Color) {
        let w = 1.1;
        for (a, b, d, e) in [
            (-5.0, -7.0, 5.0, -7.0), (-5.0, 7.0, 5.0, 7.0),
            (-5.0, -7.0, -5.0, -4.5), (5.0, -7.0, 5.0, -4.5), (-5.0, -4.5, 5.0, 4.5), (5.0, -4.5, -5.0, 4.5),
            (-5.0, 4.5, -5.0, 7.0), (5.0, 4.5, 5.0, 7.0),
        ] {
            self.line(cx + a, cy + b, cx + d, cy + e, w, c);
        }
    }
    /// 专注图标：圆环加半边饼
    pub fn focus_icon(&mut self, cx: f32, cy: f32, c: Color) {
        self.arc(cx, cy, 7.0, 1.2, 1.0, c);
        self.arc(cx, cy, 2.4, 4.0, 0.5, c);
    }
}
