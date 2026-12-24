//! 各页面的画面。只读状态，不改数据；尺寸与微软时钟（Windows 11，11.2610 版）对齐。
use super::paint::*;
use super::state::*;
use super::ui::*;
use clockcola::core::cities::{self, local_city};
use clockcola::core::model::*;
use clockcola::core::store::RingKind;
use clockcola::core::time::*;

pub const CAPTION: f32 = 32.0;
pub const NAV_W: f32 = 281.0;
/// 窗口宽于此值时导航栏固定展开；宽于 641 时显示图标栏；再窄就收起
pub const WIDE: f32 = 1000.0;
const WEEK: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];

fn md(c: &Civil) -> String {
    format!("{}月{}日 周{}", c.mo, c.d, WEEK[c.weekday() as usize])
}
fn hm(c: &Civil) -> String {
    format!("{:02}:{:02}", c.h, c.mi)
}

/// 倒计时列表里一项的显示内容，计时器与截止任务统一成同一种样子
struct Row {
    name: String,
    time: String,
    /// 剩余比例
    frac: f32,
    running: bool,
    /// 到点时刻 / 状态说明
    note: String,
    task: bool,
    overdue: bool,
    dim: bool,
    url: bool,
    source: String,
    run: Run,
}
fn row(st: &State, id: Id) -> Option<Row> {
    let now = st.now;
    if let Some(t) = st.store.timer(id) {
        let left = t.left(now);
        let running = matches!(t.run, Run::Running { .. });
        return Some(Row {
            name: t.name.clone(),
            time: hms(left),
            frac: if t.run == Run::Idle { 0.0 } else { left as f32 / t.duration.max(1) as f32 },
            running,
            note: match t.run {
                Run::Running { end_at } => {
                    let (c, n) = (local(end_at, None), local(now, None));
                    if c.date_key() == n.date_key() { hm(&c) } else { format!("{}/{} {}", c.mo, c.d, hm(&c)) }
                }
                Run::Paused { .. } => "已暂停".into(),
                Run::Done => "时间到".into(),
                Run::Idle => String::new(),
            },
            task: false, overdue: false, dim: !running, url: false, source: String::new(), run: t.run,
        });
    }
    let t = st.store.task(id)?;
    let due = t.due.unwrap_or(now);
    let left = due - now;
    let c = local(due, None);
    let whole = (due - t.created).max(1);
    Some(Row {
        name: t.title.clone(),
        time: if left > 0 { hms(left) } else { format!("+{}", hms(-left)) },
        frac: (left as f32 / whole as f32).clamp(0.0, 1.0),
        running: left > 0,
        note: format!("{}/{} 周{} {} 截止{}", c.mo, c.d, WEEK[c.weekday() as usize], hm(&c), if left.abs() < DAY { String::new() } else { format!(" · {} {}", if left > 0 { "还有" } else { "超过" }, span(left.abs())) }),
        task: true, overdue: left <= 0, dim: false, url: !t.url.is_empty(),
        source: if t.source == LOCAL { String::new() } else { t.source.clone() }, run: Run::Idle,
    })
}

pub fn build(st: &State, ui: &mut Ui) -> (f32, f32) {
    let (w, h) = (ui.w, ui.h);
    if let Some(t) = st.compact {
        compact(st, ui, t);
        return (0.0, 0.0);
    }
    if let Some(t) = st.expanded {
        caption(st, ui, 0.0);
        expanded(st, ui, t);
        if let Some(d) = &st.dlg {
            dialog(st, ui, d);
        }
        return (0.0, 0.0);
    }
    let nav_w = if w >= WIDE { NAV_W } else if w >= 641.0 { 48.0 } else { 0.0 };
    let area = r(nav_w, CAPTION, w - nav_w, h - CAPTION);
    let mut content = 0.0;
    ui.clipped(area, |ui| content = page(st, ui, area));
    // 滚动条
    if content > area.h {
        let (track, len) = (area.h - 8.0, (area.h / content * area.h).max(28.0));
        let y = area.y + 4.0 + (track - len) * st.scroll / (content - area.h);
        let c = lerp(ui.th.bg, ui.th.t3, 0.7);
        ui.fill(r(w - 6.0, y, 3.0, len), 1.5, c);
    }
    page_bar(st, ui);
    nav(st, ui, nav_w);
    caption(st, ui, nav_w);
    if let Some(d) = &st.dlg {
        dialog(st, ui, d);
    }
    if let Some(f) = &st.fly {
        flyout(ui, f);
    }
    if let Some((s, _)) = &st.toast {
        let tw = ui.text_w(s, Face::Text, 14.0) + 32.0;
        let q = R::mid(nav_w + area.w / 2.0, h - 50.0, tw.min(w - 20.0), 36.0);
        let (bg, l, t) = (ui.th.dlg, ui.th.line, ui.th.t1);
        ui.fill(q, 6.0, bg);
        ui.stroke(q, 6.0, 1.0, l);
        ui.text(q, s, 14.0, t, Align::Center);
    }
    (content, area.h)
}

fn page(st: &State, ui: &mut Ui, a: R) -> f32 {
    // 宽窗口左右留白与微软时钟一致；滚动只移动内容
    let m = if a.w >= 700.0 { 57.0 } else { 14.0 };
    let c = r(a.x + m, a.y + 22.0 - st.scroll, a.w - m * 2.0, 0.0);
    let used = match st.page {
        Page::Focus => focus(st, ui, c),
        Page::Countdown => countdown(st, ui, c),
        Page::Alarm => alarms(st, ui, c),
        Page::Stopwatch => stopwatch(st, ui, r(c.x, a.y - st.scroll, c.w, a.h)),
        Page::World => world(st, ui, r(a.x, a.y - st.scroll, a.w, a.h)),
        Page::Settings => settings(st, ui, r(c.x, c.y, c.w.min(1000.0), 0.0)),
    };
    used + 22.0 + if matches!(st.page, Page::Countdown | Page::Alarm | Page::World) { 84.0 } else { 24.0 }
}

// ---------- 窗口框架 ----------

fn caption(st: &State, ui: &mut Ui, nav_w: f32) {
    let th = ui.th;
    let fg = if st.active { th.t1 } else { th.t3 };
    let mut x = 16.0;
    if nav_w < NAV_W && st.expanded.is_none() {
        ui.icon_btn(r(4.0, 1.0, 40.0, 30.0), I_MENU, Act::NavToggle);
        x = 52.0;
    }
    ui.app_icon(x, 11.0, 16.0, st.icon);
    ui.text(r(x + 31.0, 8.0, 120.0, 22.0), "ClockCola", 12.0, fg, Align::Left);
    let w = ui.w;
    for (i, (code, act)) in [
        (if st.maximized { "\u{E923}" } else { "\u{E922}" }, Act::WinMax),
        ("\u{E921}", Act::WinMin),
        ("\u{E8BB}", Act::WinClose),
    ].into_iter().enumerate() {
        let slot = [1.0, 2.0, 0.0][i];
        let q = r(w - 46.0 * (slot + 1.0), 0.0, 46.0, CAPTION);
        let hot = ui.hot(&act);
        let close = act == Act::WinClose;
        if hot {
            ui.fill(q, 0.0, if close { 0xffc42b1c } else { th.ctl_hot });
        }
        ui.icon(q, code, 10.0, if hot && close { 0xffffffff } else { fg });
        ui.hit_with(q, act, false, 0.0);
    }
}
fn nav(st: &State, ui: &mut Ui, base: f32) {
    let th = ui.th;
    let open = st.nav_open && base < NAV_W;
    let (h, full) = (ui.h, ui.r_full());
    if open {
        ui.hit_with(full, Act::Dismiss, false, 0.0);
    }
    let w = if open { NAV_W } else { base };
    if w == 0.0 {
        return;
    }
    ui.fill(r(0.0, 0.0, w, h), 0.0, th.nav);
    if open {
        ui.fill(r(w - 1.0, 0.0, 1.0, h), 0.0, th.line);
        ui.hit_with(r(0.0, CAPTION, w, h - CAPTION), Act::Block, false, 0.0);
    }
    let items = [
        (Page::Focus, "", "专注时段"), (Page::Countdown, "", "倒计时"), (Page::Alarm, I_BELL, "闹钟"),
        (Page::Stopwatch, I_WATCH, "秒表"), (Page::World, I_WORLD, "世界时钟"), (Page::Settings, I_GEAR, "设置"),
    ];
    for (i, (p, code, label)) in items.into_iter().enumerate() {
        let y = if p == Page::Settings { h - 42.0 } else { 39.0 + i as f32 * 40.0 };
        let q = r(4.0, y, w - 9.0, 36.0);
        let act = Act::Nav(p);
        let sel = st.page == p;
        if sel || ui.hot(&act) {
            ui.fill(q, 4.0, lerp(th.nav, th.t1, if sel { 0.06 } else { 0.035 }));
        }
        if sel {
            ui.fill(r(4.0, y + 10.0, 3.0, 16.0), 1.5, th.accent);
        }
        match p {
            Page::Focus => ui.focus_icon(24.0, q.cy(), th.t1),
            Page::Countdown => ui.hourglass(24.0, q.cy(), th.t1),
            _ => ui.icon(r(14.0, y, 20.0, 36.0), code, 16.0, th.t1),
        }
        if w > 60.0 {
            ui.text(r(48.0, y, w - 60.0, 36.0), label, 14.0, th.t1, Align::Left);
        }
        ui.hit(q, act);
    }
}
/// 右下角的浮动工具条
fn page_bar(st: &State, ui: &mut Ui) {
    let e = (if st.edit_mode { I_CHECK } else { I_EDIT }, Act::EditMode);
    let v: Vec<(&str, Act)> = match st.page {
        Page::Countdown => vec![
            if st.list_view() { (I_GRID, Act::View("grid")) } else { (I_LIST, Act::View("list")) },
            e, (I_CAL, Act::AddDeadline), (I_ADD, Act::AddTimer),
        ],
        Page::Alarm => vec![e, (I_ADD, Act::AddAlarm)],
        Page::World => vec![(if st.compare { I_WORLD } else { I_COMPARE }, Act::Compare), e, (I_ADD, Act::AddCity)],
        _ => return,
    };
    let th = ui.th;
    let w = v.len() as f32 * 40.0 + 10.0;
    let q = r(ui.w - w - 20.0, ui.h - 68.0, w, 48.0);
    ui.fill(q, 8.0, if th.dark { 0xff2c2c2c } else { 0xffffffff });
    ui.stroke(q, 8.0, 1.0, th.line);
    ui.hit_with(q, Act::Block, false, 8.0);
    for (i, (code, act)) in v.into_iter().enumerate() {
        ui.icon_btn(r(q.x + 7.0 + i as f32 * 40.0, q.y + 6.0, 36.0, 36.0), code, act);
    }
}

// ---------- 倒计时 ----------

fn countdown(st: &State, ui: &mut Ui, c: R) -> f32 {
    let ids = st.shown();
    let slots = st.slots(ids.len(), c.x, c.w);
    let th = ui.th;
    if ids.is_empty() {
        ui.text(r(c.x, c.y + 120.0, c.w, 24.0), "还没有倒计时。点右下角的加号新建计时器，或点日历图标添加截止时间。", 14.0, th.t2, Align::Center);
    }
    let live = st.drag.as_ref().filter(|d| d.live);
    let draw = |ui: &mut Ui, id: Id, q: R, lifted: bool| {
        let Some(x) = row(st, id) else { return };
        if st.list_view() { list_row(st, ui, id, &x, q, lifted) } else { grid_card(st, ui, id, &x, q, lifted) }
    };
    for (&id, s) in ids.iter().zip(&slots) {
        let q = r(s.x, s.y + c.y, s.w, s.h);
        if live.is_some_and(|d| d.id == id) {
            // 落点占位框
            ui.stroke(q, 6.0, 1.5, th.accent);
        } else {
            draw(ui, id, q, false);
        }
    }
    if let (Some(d), Some(s)) = (live, slots.first()) {
        draw(ui, d.id, r(st.mouse.0 - d.grab.0, st.mouse.1 - d.grab.1, s.w, s.h), true);
    }
    slots.last().map_or(0.0, |s| s.bottom())
}

/// 播放/暂停与重置，或任务的“完成”
fn main_buttons(ui: &mut Ui, id: Id, x: &Row, cx: f32, cy: f32, d: f32, gap: f32) {
    if x.task {
        ui.round_btn(cx, cy, d, I_CHECK, true, true, Act::Done(id));
        if x.url {
            ui.round_btn(cx + gap, cy, d, I_LINK, false, true, Act::OpenUrl(id));
        }
    } else {
        ui.round_btn(cx, cy, d, if x.running { I_PAUSE } else { I_PLAY }, true, x.run != Run::Done, Act::Toggle(id));
        ui.round_btn(cx + gap, cy, d, I_RESET, false, x.run != Run::Idle, Act::Reset(id));
    }
}
fn time_color(th: &Theme, x: &Row) -> Color {
    if x.overdue { th.danger } else if x.dim { th.t2 } else { th.t1 }
}

fn list_row(st: &State, ui: &mut Ui, id: Id, x: &Row, q: R, lifted: bool) {
    let th = ui.th;
    let card = Act::Card(id);
    ui.card(q, lifted || ui.hot(&card));
    if lifted {
        ui.stroke(q, 6.0, 1.0, th.accent);
    }
    ui.hit(q, card.clone());
    // 拖动把手
    let g = if lifted || ui.hot(&card) { th.t2 } else { lerp(th.card, th.t3, 0.6) };
    for i in 0..6 {
        ui.fill(R::mid(q.x + 13.0 + (i % 2) as f32 * 5.0, q.cy() - 6.0 + (i / 2) as f32 * 6.0, 2.4, 2.4), 1.2, g);
    }
    // 窄窗口里省掉圆环、缩小数字，把位置让给名字
    let slim = q.w < 440.0;
    if !slim {
        let cx = q.x + 48.0;
        ui.arc(cx, q.cy(), 16.0, 4.0, 1.0, th.track);
        if x.frac > 0.0 {
            ui.arc(cx, q.cy(), 16.0, 4.0, x.frac, th.ring);
        }
        if x.task {
            ui.icon(R::mid(cx, q.cy(), 16.0, 16.0), I_CAL, 12.0, if x.overdue { th.danger } else { th.t2 });
        }
    }
    // 右侧从右往左排
    let mut rx = q.right() - 12.0;
    if st.edit_mode {
        ui.icon_btn(r(rx - 32.0, q.cy() - 16.0, 32.0, 32.0), I_DEL, Act::Delete(id));
        rx -= 40.0;
    } else {
        if q.w > 560.0 {
            for (code, act) in [(I_MINI, Act::Compact(Target::Countdown(id))), (I_EXPAND, Act::Expand(Target::Countdown(id)))] {
                ui.icon_btn(r(rx - 32.0, q.cy() - 16.0, 32.0, 32.0), code, act);
                rx -= 36.0;
            }
            rx -= 6.0;
        }
        main_buttons(ui, id, x, rx - 57.0, q.cy(), 30.0, 42.0);
        rx -= 84.0;
    }
    let size = if slim { 21.0 } else { 27.0 };
    let tw = ui.text_w(&x.time.replace(|c: char| c.is_ascii_digit(), "0"), Face::Num, size) + 6.0;
    ui.num(r(rx - tw, q.y, tw, q.h), &x.time, size, time_color(th, x), Align::Right);
    let nx = q.x + if slim { 32.0 } else { 78.0 };
    let nw = rx - tw - 12.0 - nx;
    if x.note.is_empty() {
        ui.bold(r(nx, q.y, nw, q.h), &x.name, 14.0, th.t1, Align::Left);
        return;
    }
    ui.bold(r(nx, q.y + 11.0, nw, 20.0), &x.name, 14.0, th.t1, Align::Left);
    let mut sx = nx;
    if x.running && !x.task {
        ui.icon(r(sx, q.y + 34.0, 12.0, 18.0), I_BELL, 11.0, th.t2);
        sx += 18.0;
    }
    if !x.source.is_empty() {
        let w = ui.text_w(&x.source, Face::Text, 11.0) + 12.0;
        ui.fill(r(sx, q.y + 35.0, w, 17.0), 3.0, th.ctl);
        ui.text(r(sx, q.y + 35.0, w, 17.0), &x.source, 11.0, th.t2, Align::Center);
        sx += w + 7.0;
    }
    ui.text(r(sx, q.y + 33.0, nx + nw - sx, 20.0), &x.note, 12.0, if x.overdue { th.danger } else { th.t2 }, Align::Left);
}

fn dial(ui: &mut Ui, x: &Row, cx: f32, cy: f32, rad: f32, w: f32, size: f32) {
    let th = ui.th;
    ui.arc(cx, cy, rad, w, 1.0, th.track);
    if x.frac > 0.0 {
        ui.arc(cx, cy, rad, w, x.frac, th.ring);
    }
    // 位数多时缩小字号，保证放得进圆环
    let size = size * (8.6 / x.time.len() as f32).min(1.0);
    ui.num(R::mid(cx, cy - size * 0.1, rad * 2.0, size * 1.5), &x.time, size, time_color(th, x), Align::Center);
    if x.note.is_empty() || x.task {
        return;
    }
    let nw = ui.text_w(&x.note, Face::Text, 12.0) + if x.running { 34.0 } else { 20.0 };
    let p = R::mid(cx, cy + size, nw, 24.0);
    ui.fill(p, 12.0, th.ctl);
    if x.running {
        ui.icon(r(p.x + 9.0, p.y, 12.0, 24.0), I_BELL, 11.0, th.t1);
        ui.text(r(p.x + 25.0, p.y, p.w - 25.0, 24.0), &x.note, 12.0, th.t1, Align::Left);
    } else {
        ui.text(p, &x.note, 12.0, th.t2, Align::Center);
    }
}
fn grid_card(st: &State, ui: &mut Ui, id: Id, x: &Row, q: R, lifted: bool) {
    let th = ui.th;
    let card = Act::Card(id);
    ui.card(q, lifted || ui.hot(&card));
    if lifted {
        ui.stroke(q, 6.0, 1.0, th.accent);
    }
    ui.hit(q, card);
    ui.bold(r(q.x + 15.0, q.y + 9.0, q.w - 100.0, 22.0), &x.name, 14.0, th.t1, Align::Left);
    if st.edit_mode {
        ui.icon_btn(r(q.right() - 40.0, q.y + 4.0, 32.0, 32.0), I_DEL, Act::Delete(id));
    } else {
        ui.icon_btn(r(q.right() - 75.0, q.y + 4.0, 32.0, 32.0), I_EXPAND, Act::Expand(Target::Countdown(id)));
        ui.icon_btn(r(q.right() - 35.0, q.y + 4.0, 32.0, 32.0), I_MINI, Act::Compact(Target::Countdown(id)));
    }
    dial(ui, x, q.cx(), q.y + 151.0, 98.0, 14.0, 38.0);
    if x.task {
        let c = local(st.store.task(id).and_then(|t| t.due).unwrap_or(st.now), None);
        ui.text(R::mid(q.cx(), q.y + 186.0, 150.0, 20.0), &format!("{}/{} {} 截止", c.mo, c.d, hm(&c)), 12.0, if x.overdue { th.danger } else { th.t2 }, Align::Center);
        if !x.source.is_empty() {
            ui.text(R::mid(q.cx(), q.y + 204.0, 120.0, 18.0), &x.source, 11.0, th.t3, Align::Center);
        }
    }
    let solo = x.task && !x.url;
    main_buttons(ui, id, x, if solo { q.cx() } else { q.cx() - 21.0 }, q.y + 286.0, 30.0, 42.0);
}

/// 放大显示
fn expanded(st: &State, ui: &mut Ui, t: Target) {
    let (w, h) = (ui.w, ui.h);
    let th = ui.th;
    ui.icon_btn(r(w - 50.0, CAPTION + 10.0, 36.0, 36.0), I_SHRINK, Act::Leave);
    match t {
        Target::Countdown(id) => {
            let Some(x) = row(st, id) else { return };
            let rad = ((h - 250.0).min(w - 80.0) / 2.0).clamp(70.0, 340.0);
            let cy = CAPTION + 60.0 + rad;
            ui.bold(r(40.0, CAPTION + 14.0, w - 100.0, 30.0), &x.name, 20.0, th.t1, Align::Center);
            dial(ui, &x, w / 2.0, cy + 10.0, rad, (rad * 0.13).min(26.0), rad * 0.4);
            if x.task {
                ui.text(r(20.0, cy + rad * 0.32, w - 40.0, 26.0), &x.note, 14.0, if x.overdue { th.danger } else { th.t2 }, Align::Center);
            }
            let solo = x.task && !x.url;
            main_buttons(ui, id, &x, w / 2.0 - if solo { 0.0 } else { 44.0 }, h - 70.0, 64.0, 88.0);
        }
        Target::Stopwatch => {
            stopwatch(st, ui, r(40.0, CAPTION, w - 80.0, h - CAPTION));
        }
        Target::Focus => {}
    }
}

/// 置顶小窗
fn compact(st: &State, ui: &mut Ui, t: Target) {
    let (w, h) = (ui.w, ui.h);
    let th = ui.th;
    let (name, x) = match t {
        Target::Countdown(id) => {
            let Some(x) = row(st, id) else { return };
            (x.name.clone(), Some((id, x)))
        }
        Target::Stopwatch => ("秒表".into(), None),
        Target::Focus => (focus_title(st), None),
    };
    ui.text(r(12.0, 4.0, w - 90.0, 28.0), &name, 12.0, th.t2, Align::Left);
    ui.icon_btn(r(w - 72.0, 3.0, 32.0, 28.0), I_UNMINI, Act::Leave);
    ui.icon_btn(r(w - 37.0, 3.0, 32.0, 28.0), I_X, Act::WinClose);
    let size = ((h - 100.0) * 0.72).min(w * 0.19).max(22.0);
    let mid = r(0.0, 30.0, w, h - 86.0);
    match t {
        Target::Countdown(id) => {
            let x = x.unwrap().1;
            let size = size * (8.6 / x.time.len() as f32).min(1.0);
            ui.num(mid, &x.time, size, time_color(th, &x), Align::Center);
            let solo = x.task && !x.url;
            main_buttons(ui, id, &x, w / 2.0 - if solo { 0.0 } else { 22.0 }, h - 32.0, 34.0, 44.0);
            progress_line(ui, x.frac);
        }
        Target::Stopwatch => {
            let s = &st.store.d.stopwatch;
            ui.num(mid, &sw_text(s.elapsed(st.now), true), size, th.t1, Align::Center);
            sw_buttons(ui, s, w / 2.0, h - 32.0, 34.0, 44.0);
        }
        Target::Focus => {
            if let Some(f) = &st.store.d.focus.run {
                let left = f.left(st.now);
                ui.num(mid, &ms_text(left), size, th.t1, Align::Center);
                focus_buttons(ui, f, w / 2.0, h - 32.0, 34.0, 44.0);
                progress_line(ui, left as f32 / f.seg().1 as f32);
            }
        }
    }
}
fn progress_line(ui: &mut Ui, frac: f32) {
    let (w, h, c) = (ui.w, ui.h, ui.th.ring);
    ui.fill(r(0.0, h - 3.0, w * frac, 3.0), 0.0, c);
}

// ---------- 专注时段 ----------

fn ms_text(ms: i64) -> String {
    let s = (ms.max(0) + 999) / 1000;
    if s >= 3600 { hms(ms) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}
fn focus_title(st: &State) -> String {
    match st.store.d.focus.run.as_ref().map(|f| f.seg().0) {
        Some(Phase::Focus) => "专注中",
        Some(Phase::Break) => "休息中",
        Some(Phase::LongBreak) => "长休息中",
        None => "专注时段",
    }.into()
}
fn focus_buttons(ui: &mut Ui, f: &FocusRun, cx: f32, cy: f32, d: f32, gap: f32) {
    let paused = matches!(f.run, Run::Paused { .. });
    ui.round_btn(cx - gap, cy, d, if paused { I_PLAY } else { I_PAUSE }, true, true, Act::FocusToggle);
    ui.round_btn(cx, cy, d, I_NEXT, false, true, Act::FocusNext);
    ui.round_btn(cx + gap, cy, d, I_STOP, false, true, Act::FocusStop);
}
fn minutes(ms: i64) -> (String, &'static str) {
    let m = ms / MIN;
    if m >= 60 && m % 60 == 0 { ((m / 60).to_string(), "小时") } else if m >= 60 { (format!("{:.1}", m as f32 / 60.0), "小时") } else { (m.to_string(), "分钟") }
}
fn focus(st: &State, ui: &mut Ui, c: R) -> f32 {
    let th = ui.th;
    let two = c.w >= 590.0;
    // 左右边距比其他页窄，和微软时钟一致
    let x0 = if two { c.x - 24.0 } else { c.x };
    let full = if two { c.w + 48.0 } else { c.w };
    let w = if two { ((full - PAD) / 2.0).min(448.0) } else { full };
    let a = r(x0, c.y - 8.0, w, 422.0);
    let b = if two { r(a.right() + PAD, a.y, w, 422.0) } else { r(x0, a.bottom() + PAD, w, 422.0) };
    let f = &st.store.d.focus;

    ui.card(a, false);
    match &f.run {
        None => {
            ui.bold(r(a.x, a.y + 36.0, w, 30.0), "准备好专注了吗？", 20.0, th.t1, Align::Center);
            ui.text(r(a.x + 24.0, a.y + 72.0, w - 48.0, 44.0), "选好时长就开始。较长的时段会自动安排休息，\n时间到了会提醒你。", 13.0, th.t2, Align::Wrap);
            let q = r(a.cx() - 80.0, a.y + 132.0, 160.0, 88.0);
            ui.fill(q, 4.0, th.ctl);
            ui.fill(r(q.x, q.bottom() - 1.0, q.w, 1.0), 0.0, th.t3);
            ui.fill(r(q.x + 111.0, q.y, 1.0, q.h), 0.0, th.card);
            let editing = st.num_edit.as_ref().filter(|n| n.0 == "focus_total").map(|n| n.1.clone());
            let shown = editing.clone().unwrap_or(f.total_min.to_string());
            ui.thin(r(q.x, q.y + 8.0, 111.0, 56.0), &shown, 40.0, th.t1, Align::Center);
            if editing.is_some() {
                ui.stroke(r(q.x, q.y, 111.0, q.h), 4.0, 2.0, th.accent);
            }
            ui.text(r(q.x, q.y + 60.0, 111.0, 20.0), "分钟", 12.0, th.t2, Align::Center);
            ui.hit(r(q.x, q.y, 111.0, q.h), Act::SetNum("focus_total"));
            ui.icon_btn(r(q.x + 112.0, q.y, 48.0, 44.0), I_UP, Act::FocusStep(5));
            ui.icon_btn(r(q.x + 112.0, q.y + 44.0, 48.0, 43.0), I_DOWN, Act::FocusStep(-5));
            let n = st.store.focus_plan(f.total_min, f.skip_breaks).iter().filter(|p| p.0 != Phase::Focus).count();
            let s = if n == 0 { "中间不休息".to_string() } else { format!("中间休息 {n} 次") };
            ui.text(r(a.x, a.y + 234.0, w, 24.0), &s, 14.0, th.t1, Align::Center);
            ui.checkbox(a.cx() - 48.0, a.y + 278.0, "跳过休息", f.skip_breaks, Act::FocusSkip);
            let task = f.task.and_then(|i| st.store.task(i));
            if let Some(t) = task {
                ui.text(r(a.x + 20.0, a.y + 368.0, w - 40.0, 24.0), &format!("任务：{}", t.title), 13.0, th.t2, Align::Center);
            }
            ui.btn(R::mid(a.cx(), a.y + 335.0, 180.0, 32.0), I_PLAY, "开始专注时段", true, Act::FocusStart);
        }
        Some(run) => {
            ui.icon_btn(r(a.right() - 41.0, a.y + 4.0, 32.0, 32.0), I_MINI, Act::Compact(Target::Focus));
            let (left, (phase, len)) = (run.left(st.now), run.seg());
            let n = run.plan.iter().filter(|p| p.0 == Phase::Focus).count();
            let k = run.plan[..=run.idx].iter().filter(|p| p.0 == Phase::Focus).count();
            let title = if phase == Phase::Focus { format!("专注（第 {k} 段，共 {n} 段）") } else { focus_title(st) };
            ui.bold(r(a.x, a.y + 24.0, w, 30.0), &title, 18.0, th.t1, Align::Center);
            let cy = a.y + 178.0;
            ui.arc(a.cx(), cy, 98.0, 14.0, 1.0, th.track);
            ui.arc(a.cx(), cy, 98.0, 14.0, left as f32 / len as f32, th.ring);
            ui.num(R::mid(a.cx(), cy - 4.0, 180.0, 60.0), &ms_text(left), 38.0, th.t1, Align::Center);
            if matches!(run.run, Run::Paused { .. }) {
                ui.text(R::mid(a.cx(), cy + 34.0, 100.0, 20.0), "已暂停", 12.0, th.t2, Align::Center);
            }
            let next = match run.plan.get(run.idx + 1) {
                Some((Phase::Focus, l)) => format!("接下来：专注 {} 分钟", l / MIN),
                Some((_, l)) => format!("接下来：休息 {} 分钟", l / MIN),
                None => "这是最后一段".into(),
            };
            ui.text(r(a.x, a.y + 296.0, w, 22.0), &next, 13.0, th.t2, Align::Center);
            if let Some(t) = run.task.and_then(|i| st.store.task(i)) {
                ui.text(r(a.x + 20.0, a.y + 318.0, w - 40.0, 22.0), &format!("任务：{}", t.title), 13.0, th.t2, Align::Center);
            }
            focus_buttons(ui, run, a.cx(), a.y + 376.0, 40.0, 54.0);
        }
    }

    ui.card(b, false);
    ui.bold(r(b.x + 15.0, b.y + 8.0, 200.0, 22.0), "每日进度", 14.0, th.t1, Align::Left);
    ui.icon_btn(r(b.right() - 40.0, b.y + 4.0, 32.0, 32.0), I_EDIT, Act::EditGoal);
    let (today, yest, streak) = st.store.progress(st.now);
    let goal = st.store.d.settings.goal_min * MIN;
    let cy = b.y + 208.0;
    let rad = 95.0f32.min(w * 0.22);
    ui.arc(b.cx(), cy, rad, 18.0, 1.0, th.track);
    if today > 0 {
        ui.arc(b.cx(), cy, rad, 18.0, today as f32 / goal as f32, th.ring);
    }
    let side = w * 0.376;
    for (x, label, (v, unit)) in [
        (b.cx() - side, "昨天", minutes(yest)),
        (b.cx(), "每日目标", minutes(goal)),
        (b.cx() + side, "连续达标", (streak.to_string(), "天")),
    ] {
        ui.text(R::mid(x, cy - 32.0, 110.0, 20.0), label, 13.0, th.t1, Align::Center);
        ui.num(R::mid(x, cy + 2.0, 110.0, 44.0), &v, 32.0, th.t1, Align::Center);
        ui.text(R::mid(x, cy + 33.0, 110.0, 20.0), unit, 13.0, th.t1, Align::Center);
    }
    let (v, u) = minutes(today);
    ui.text(r(b.x, b.y + 318.0, w, 22.0), &format!("今天已专注：{v} {u}"), 14.0, th.t1, Align::Center);

    // 任务
    let mut tasks: Vec<&Task> = st.store.d.tasks.iter().collect();
    tasks.sort_by_key(|t| (t.done, t.due.is_none(), t.due, t.id));
    let y = b.bottom().max(a.bottom()) + PAD;
    let k = r(x0, y, w, 80.0 + tasks.len().max(1) as f32 * 48.0);
    ui.card(k, false);
    ui.icon(r(k.x + 15.0, k.y + 9.0, 18.0, 22.0), I_CHECK, 16.0, th.accent);
    ui.bold(r(k.x + 42.0, k.y + 9.0, 200.0, 22.0), "任务", 14.0, th.t1, Align::Left);
    ui.icon_btn(r(k.right() - 41.0, k.y + 4.0, 32.0, 32.0), I_ADD, Act::AddTask);
    let tip = if tasks.is_empty() { "没有任务。点加号添加，或由待办软件同步过来。" } else { "选一个任务，专注时间会记到它上面" };
    ui.text(r(k.x + 15.0, k.y + 40.0, w - 30.0, 24.0), tip, 13.0, th.t2, Align::Left);
    let picked = f.run.as_ref().map_or(f.task, |r| r.task);
    for (i, t) in tasks.iter().enumerate() {
        let q = r(k.x + 16.0, k.y + 71.0 + i as f32 * 48.0, w - 32.0, 42.0);
        let act = Act::PickTask(t.id);
        ui.fill(q, 4.0, if ui.hot(&act) { th.ctl_hot } else { th.ctl });
        if picked == Some(t.id) && !t.done {
            ui.stroke(q, 4.0, 2.0, th.accent);
        }
        if !t.done {
            ui.hit(q, act);
        }
        // 完成圆圈
        let o = R::mid(q.x + 17.0, q.cy(), 18.0, 18.0);
        if t.done {
            ui.fill(o, 9.0, th.accent);
            ui.icon(o, I_CHECK, 11.0, th.on_accent);
        } else {
            ui.stroke(o, 9.0, 1.0, th.t3);
        }
        ui.hit_with(R::mid(o.cx(), o.cy(), 32.0, 32.0), Act::Done(t.id), true, 16.0);
        let mut right = q.right() - 10.0;
        if t.source == LOCAL && t.done {
            ui.icon_btn(r(right - 28.0, q.cy() - 14.0, 28.0, 28.0), I_DEL, Act::Delete(t.id));
            right -= 34.0;
        }
        let mut info = String::new();
        if t.focus_ms >= MIN {
            info = format!("已专注 {}", span(t.focus_ms));
        }
        if let Some(d) = t.due.filter(|_| !t.done) {
            let s = if d > st.now { format!("还剩 {}", span(d - st.now)) } else { "已超时".into() };
            info = if info.is_empty() { s } else { format!("{info} · {s}") };
        }
        let iw = if info.is_empty() { 0.0 } else { ui.text_w(&info, Face::Text, 12.0) + 6.0 };
        ui.text(r(right - iw, q.y, iw, q.h), &info, 12.0, th.t3, Align::Right);
        ui.text(r(q.x + 34.0, q.y, right - iw - q.x - 42.0, q.h), &t.title, 14.0, if t.done { th.t3 } else { th.t1 }, Align::Left);
    }
    k.bottom() - c.y
}

// ---------- 闹钟 ----------

fn alarms(st: &State, ui: &mut Ui, c: R) -> f32 {
    let th = ui.th;
    let list = &st.store.d.alarms;
    if list.is_empty() {
        ui.text(r(c.x, c.y + 120.0, c.w, 24.0), "还没有闹钟。点右下角的加号新建。", 14.0, th.t2, Align::Center);
        return 200.0;
    }
    let cols = (((c.w + PAD) / (299.0 + PAD)) as usize).max(1);
    let cw = (c.w - PAD * (cols - 1) as f32) / cols as f32;
    for (i, a) in list.iter().enumerate() {
        let q = r(c.x + (i % cols) as f32 * (cw + PAD), c.y + (i / cols) as f32 * (180.0 + PAD), cw, 180.0);
        let card = Act::AlarmCard(a.id);
        ui.card(q, ui.hot(&card));
        ui.hit(q, card);
        let fg = if a.enabled { th.t1 } else { th.t3 };
        ui.num(r(q.x + 13.0, q.y - 7.0, 220.0, 84.0), &format!("{}:{:02}", a.hour, a.minute), 68.0, fg, Align::Left);
        let next = a.snooze.unwrap_or_else(|| clockcola::core::store::Store::next_ring(a, st.now));
        let s = match (a.snooze, a.enabled) {
            (Some(t), _) => format!("已推迟到 {}", hm(&local(t, None))),
            (None, true) => format!("{}后响铃", span(next - st.now + MIN - 1)),
            (None, false) => "已关闭".into(),
        };
        ui.icon(r(q.x + 14.0, q.y + 72.0, 14.0, 20.0), I_BELL, 13.0, th.t2);
        ui.text(r(q.x + 34.0, q.y + 72.0, q.w - 50.0, 20.0), &s, 12.0, th.t2, Align::Left);
        ui.bold(r(q.x + 14.0, q.y + 95.0, q.w - 28.0, 28.0), &a.name, 17.0, fg, Align::Left);
        for d in 0..7 {
            let on = a.days >> d & 1 == 1;
            let o = R::mid(q.x + 29.0 + d as f32 * 36.0, q.y + 144.0, 28.0, 28.0);
            if on {
                ui.fill(o, 14.0, if a.enabled { th.accent } else { th.ctl_hot });
            }
            let c = if on && a.enabled { th.on_accent } else if on { th.t2 } else { th.t3 };
            ui.text(o, WEEK[d], 12.0, c, Align::Center);
        }
        if st.edit_mode {
            ui.icon_btn(r(q.right() - 42.0, q.y + 6.0, 32.0, 32.0), I_DEL, Act::AlarmDelete(a.id));
        } else {
            ui.toggle(q.right() - 59.0, q.y + 23.0, a.enabled, Act::AlarmToggle(a.id));
        }
    }
    list.len().div_ceil(cols) as f32 * (180.0 + PAD)
}

// ---------- 秒表 ----------

fn sw_text(ms: i64, cs: bool) -> String {
    let s = format!("{:02}:{:02}:{:02}", ms / HOUR, ms / MIN % 60, ms / SEC % 60);
    if cs { format!("{s}.{:02}", ms % 1000 / 10) } else { s }
}
fn sw_buttons(ui: &mut Ui, s: &Stopwatch, cx: f32, cy: f32, d: f32, gap: f32) {
    let run = s.since.is_some();
    ui.round_btn(cx - gap, cy, d, if run { I_PAUSE } else { I_PLAY }, true, true, Act::SwToggle);
    ui.round_btn(cx, cy, d, I_FLAG, false, run, Act::SwLap);
    ui.round_btn(cx + gap, cy, d, I_RESET, false, s.acc > 0 || run, Act::SwReset);
}
fn stopwatch(st: &State, ui: &mut Ui, a: R) -> f32 {
    let th = ui.th;
    let s = &st.store.d.stopwatch;
    let big = st.expanded.is_some();
    let k = if big { (a.w / 520.0).clamp(0.6, 1.9) } else { (a.w / 520.0).clamp(0.6, 1.0) };
    let t = s.elapsed(st.now);
    let c = if s.since.is_some() { th.t1 } else { th.t2 };
    // 有计次时整体上移，给表格让位
    let y = if s.laps.is_empty() { (a.y + a.h * 0.163).max(a.y + 70.0) } else { a.y + 60.0 };
    let (main, cs) = (sw_text(t, false), format!(".{:02}", t % 1000 / 10));
    let size = 100.0 * k;
    // 数字等宽，直接按字符宽度算出三段的中心
    let d = ui.text_w("0", Face::NumThin, size);
    let colon = ui.text_w(":", Face::NumThin, size);
    let digits = (t / HOUR).max(1).to_string().len().max(2) as f32;
    let mw = d * (digits + 4.0) + colon * 2.0;
    let cw = ui.text_w(".00", Face::NumThin, size * 0.75);
    let x = a.cx() - (mw + cw) / 2.0;
    ui.thin(r(x, y, mw + 4.0, size * 1.1), &main, size, c, Align::Left);
    ui.thin(r(x + mw, y + size * 0.13, cw + 8.0, size), &cs, size * 0.75, c, Align::Left);
    let hx = x + d * digits / 2.0;
    for (cx, l) in [(hx, "小时"), (x + d * (digits + 1.0) + colon, "分钟"), (x + d * (digits + 3.0) + colon * 2.0, "秒")] {
        ui.text(R::mid(cx, y + size * 1.22, 80.0, 26.0), l, 18.0 * k.min(1.0), th.t2, Align::Center);
    }
    if !big {
        ui.icon_btn(r(x + mw + cw - 72.0, y - 32.0, 32.0, 32.0), I_EXPAND, Act::Expand(Target::Stopwatch));
        ui.icon_btn(r(x + mw + cw - 32.0, y - 32.0, 32.0, 32.0), I_MINI, Act::Compact(Target::Stopwatch));
    }
    let by = y + size * 1.22 + 84.0;
    sw_buttons(ui, s, a.cx(), by, 64.0, 88.0);
    if s.laps.is_empty() {
        return by + 60.0 - a.y;
    }
    let w = a.w.min(560.0);
    let q = r(a.cx() - w / 2.0, by + 56.0, w, 0.0);
    let cols = [q.x + 16.0, q.x + w * 0.38, q.x + w * 0.70];
    for (x, l) in cols.iter().zip(["计次", "用时", "总计"]) {
        ui.text(r(*x, q.y, 120.0, 28.0), l, 13.0, th.t2, Align::Left);
    }
    ui.icon_btn(r(q.right() - 36.0, q.y - 2.0, 32.0, 30.0), I_COPY, Act::SwCopy);
    ui.fill(r(q.x, q.y + 32.0, w, 1.0), 0.0, th.line);
    let part: Vec<i64> = s.laps.iter().enumerate().map(|(i, t)| t - if i > 0 { s.laps[i - 1] } else { 0 }).collect();
    let (min, max) = (*part.iter().min().unwrap(), *part.iter().max().unwrap());
    // 只在屏幕放得下的范围内画，计次很多时也不慢
    for (n, i) in (0..part.len()).rev().enumerate() {
        let y = q.y + 38.0 + n as f32 * 32.0;
        if big && y > a.bottom() - 32.0 {
            break;
        }
        let tag = if part.len() < 2 || min == max { "" } else if part[i] == min { "最快" } else if part[i] == max { "最慢" } else { "" };
        ui.text(r(cols[0], y, 60.0, 30.0), &(i + 1).to_string(), 14.0, th.t1, Align::Left);
        ui.text(r(cols[0] + 40.0, y, 60.0, 30.0), tag, 12.0, th.accent, Align::Left);
        ui.text(r(cols[1], y, 160.0, 30.0), &sw_text(part[i], true), 14.0, th.t1, Align::Left);
        ui.text(r(cols[2], y, 160.0, 30.0), &sw_text(s.laps[i], true), 14.0, th.t2, Align::Left);
    }
    q.y + 38.0 + part.len() as f32 * 32.0 - a.y
}

// ---------- 世界时钟 ----------

/// 太阳直射点（经度、纬度），精度约 1 度，够画晨昏线
fn sun(ms: i64) -> [f32; 2] {
    let c = Civil::from_ms(ms);
    let day = (days_from_civil(c.y, c.mo, c.d) - days_from_civil(c.y, 1, 1)) as f32;
    let decl = -23.44 * ((day + 10.0) / 365.25 * std::f32::consts::TAU).cos();
    let b = (day - 81.0) / 364.0 * std::f32::consts::TAU;
    let eot = 9.87 * (2.0 * b).sin() - 7.53 * b.cos() - 1.5 * b.sin();
    let h = c.h as f32 + c.mi as f32 / 60.0 + eot / 60.0;
    [-15.0 * (h - 12.0), decl]
}
fn is_day(s: [f32; 2], lat: f32, lon: f32) -> bool {
    let (a, d) = (lat.to_radians(), s[1].to_radians());
    a.sin() * d.sin() + a.cos() * d.cos() * (lon - s[0]).to_radians().cos() > 0.0
}
fn offset_text(m: i64) -> String {
    match m {
        0 => "与本地相同".into(),
        _ => {
            let h = m.abs() / 60;
            let mi = m.abs() % 60;
            let t = match (h, mi) { (0, mi) => format!("{mi} 分钟"), (h, 0) => format!("{h} 小时"), (h, mi) => format!("{h} 小时 {mi} 分") };
            format!("比本地{} {t}", if m > 0 { "快" } else { "慢" })
        }
    }
}
/// 本地时间 + 用户添加的城市
struct Place {
    name: String,
    tz: Option<Tz>,
    pos: Option<(f32, f32)>,
}
fn places(st: &State) -> Vec<Place> {
    let mut v = vec![Place { name: "本地时间".into(), tz: None, pos: local_city().map(|c| (c.lat, c.lon)) }];
    v.extend(st.store.d.cities.iter().filter_map(|k| cities::find(k)).map(|c| Place { name: c.name.into(), tz: find_tz(c.tz), pos: Some((c.lat, c.lon)) }));
    v
}
fn world(st: &State, ui: &mut Ui, a: R) -> f32 {
    let th = ui.th;
    let list = places(st);
    let now = st.now / MIN * MIN;
    let s = sun(now);
    let here = offset_min(now, None);
    if st.compare {
        return compare(st, ui, a, &list, now);
    }
    let side = a.w >= 860.0;
    let lw = if side { 400.0f32.max(a.w * 0.37).min(500.0) } else { a.w - 28.0 };
    let mw = if side { a.w - lw - 66.0 } else { a.w };
    let mh = mw * (MAP_LAT.0 - MAP_LAT.1) / 360.0;
    let m = r(a.x, if side { a.y + ((a.h - mh) / 2.0).max(0.0) } else { a.y }, mw, mh);
    ui.map(m, s);
    let mut dots: Vec<(f32, f32, String, String)> = vec![];
    for p in &list[1..] {
        if let Some((lat, lon)) = p.pos {
            let x = m.x + (lon + 180.0) / 360.0 * m.w;
            let y = m.y + (MAP_LAT.0 - lat) / (MAP_LAT.0 - MAP_LAT.1) * m.h;
            dots.push((x, y, p.name.clone(), hm(&local(now, p.tz.as_ref()))));
        }
    }
    let mut used: Vec<R> = vec![];
    for (x, y, name, time) in dots {
        ui.fill(R::mid(x, y, 9.0, 9.0), 4.5, th.bg);
        ui.fill(R::mid(x, y, 6.0, 6.0), 3.0, th.accent);
        // 标签与已有标签重叠时不画，只留圆点
        let label = format!("{name} {time}");
        let w = ui.text_w(&label, Face::Text, 11.0) + 10.0;
        let lx = if x + w + 8.0 > m.right() { x - w - 7.0 } else { x + 7.0 };
        let q = r(lx, y - 9.0, w, 18.0);
        if used.iter().any(|u| q.x < u.right() && u.x < q.right() && q.y < u.bottom() && u.y < q.bottom()) {
            continue;
        }
        ui.fill(q, 4.0, th.card);
        ui.text(q, &label, 11.0, th.t1, Align::Center);
        used.push(q);
    }
    let (x, mut y) = if side { (a.right() - lw - 33.0, a.y + 26.0) } else { (a.x + 14.0, m.bottom() + 14.0) };
    for (i, p) in list.iter().enumerate() {
        let q = r(x, y, lw, 64.0);
        ui.card(q, false);
        let c = local(now, p.tz.as_ref());
        let day = p.pos.map_or((6..18).contains(&c.h), |(la, lo)| is_day(s, la, lo));
        ui.icon(r(q.x + 12.0, q.y, 24.0, q.h), if day { I_SUN } else { I_MOON }, 16.0, th.t1);
        ui.num(r(q.x + 52.0, q.y, 84.0, q.h), &hm(&c), 21.0, th.t1, Align::Left);
        ui.text(r(q.x + 146.0, q.y + 10.0, q.w - 200.0, 22.0), &p.name, 14.0, th.t1, Align::Left);
        let off = if i == 0 { md(&c) } else { format!("{}，{}", md(&c), offset_text(offset_min(now, p.tz.as_ref()) - here)) };
        ui.text(r(q.x + 146.0, q.y + 33.0, q.w - 156.0, 20.0), &off, 12.0, th.t2, Align::Left);
        if i > 0 && st.edit_mode {
            ui.icon_btn(r(q.right() - 42.0, q.y + 6.0, 32.0, 32.0), I_DEL, Act::CityDelete(i - 1));
        }
        y += 70.0;
    }
    y - a.y
}
/// 时间对照：每行一个城市，每列一个小时，鼠标所在列高亮
fn compare(st: &State, ui: &mut Ui, a: R, list: &[Place], now: i64) -> f32 {
    let th = ui.th;
    let (x0, name_w) = (a.x + 24.0, 130.0);
    let col = 46.0;
    let n = (((a.w - 48.0 - name_w) / col) as i64).clamp(1, 48);
    let start = now - now.rem_euclid(HOUR);
    let rows = list.len() as f32;
    let y0 = a.y + 64.0;
    let mx = st.mouse.0 - x0 - name_w;
    let inside = mx >= 0.0 && mx < n as f32 * col && st.mouse.1 > a.y + 20.0 && st.mouse.1 < y0 + rows * 58.0;
    let pick = if inside { (mx / col) as i64 } else { 0 };
    ui.text(r(x0, a.y + 24.0, a.w - 48.0, 24.0), "移动鼠标选一个小时，对照各地时间。第一列是现在这个小时。", 13.0, th.t2, Align::Left);
    for (i, p) in list.iter().enumerate() {
        let q = r(x0, y0 + i as f32 * 58.0, name_w + n as f32 * col, 52.0);
        ui.card(q, false);
        ui.bold(r(q.x + 12.0, q.y + 6.0, name_w - 20.0, 22.0), &p.name, 14.0, th.t1, Align::Left);
        let at = local(start + pick * HOUR, p.tz.as_ref());
        ui.text(r(q.x + 12.0, q.y + 27.0, name_w - 14.0, 18.0), &format!("{} {}", md(&at), hm(&at)), 11.0, th.t2, Align::Left);
        for k in 0..n {
            let c = local(start + k * HOUR, p.tz.as_ref());
            let cell = r(x0 + name_w + k as f32 * col + 2.0, q.y + 8.0, col - 4.0, 36.0);
            // 工作时间最亮，清晨傍晚次之，夜里最暗
            let level = match c.h { 9..=17 => 0.30, 7..=8 | 18..=21 => 0.13, _ => 0.0 };
            ui.fill(cell, 4.0, lerp(th.card, th.ring, level));
            let s = if c.mi == 0 { c.h.to_string() } else { hm(&c) };
            ui.text(cell, &s, if c.mi == 0 { 14.0 } else { 11.0 }, if level > 0.0 { th.t1 } else { th.t3 }, Align::Center);
        }
    }
    ui.stroke(r(x0 + name_w + pick as f32 * col, y0 - 4.0, col, rows * 58.0 + 2.0), 6.0, 2.0, th.accent);
    64.0 + rows * 58.0
}

// ---------- 设置 ----------

enum Ctl<'a> {
    Flag(&'static str, bool),
    Num(&'static str, i64, i64),
    Menu(&'static str, &'a str),
    Btn(&'static str, &'static str, Act),
    Auto(bool),
    None,
}
fn settings(st: &State, ui: &mut Ui, c: R) -> f32 {
    let th = ui.th;
    let s = &st.store.d.settings;
    let mut y = c.y - 10.0;
    ui.bold(r(c.x, y, 300.0, 50.0), "设置", 34.0, th.t1, Align::Left);
    y += 62.0;
    let theme = match s.theme.as_str() { "light" => "浅色", "dark" => "深色", _ => "跟随系统" };
    let api_note = if !st.api_err.is_empty() { st.api_err.as_str() } else { "允许本机的命令行（cola）、AI 和待办软件读取和操作时钟；只限当前用户" };
    let long = if s.long_break_every > 0 { format!("每完成 {} 段专注，休息得久一点；0 表示不用", s.long_break_every) } else { "现在不使用；填 4 就是标准番茄钟".into() };
    let groups: Vec<(&str, Vec<(&str, &str, &str, Ctl)>)> = vec![
        ("倒计时", vec![
            ("", "计时最大时长（小时）", "单个计时器最多能设多少小时，可填 1 到 9999", Ctl::Num("max_hours", s.max_hours, 10)),
            (I_LIST, "显示方式", "列表或卡片，两种都能拖动排序", Ctl::Menu("countdown_view", if s.countdown_view == "list" { "列表" } else { "卡片" })),
            (I_NOTE, "到点铃声", "计时结束和任务到截止时间时播放", Ctl::Menu("timer_sound", sound_name(&s.timer_sound))),
        ]),
        ("专注时段", vec![
            ("f", "专注时长（分钟）", "每一段专注的长度", Ctl::Num("focus_min", s.focus_min, 5)),
            (I_SNOOZE, "休息时长（分钟）", "两段专注之间的休息", Ctl::Num("break_min", s.break_min, 1)),
            (I_NEXT, "长休息间隔（段）", &long, Ctl::Num("long_break_every", s.long_break_every, 1)),
            (I_MOON, "长休息时长（分钟）", "长休息的长度", Ctl::Num("long_break_min", s.long_break_min, 5)),
            (I_FLAG, "每日目标（分钟）", "达到后计入连续达标天数", Ctl::Num("goal_min", s.goal_min, 15)),
            (I_NOTE, "专注结束铃声", "一段专注结束时播放", Ctl::Menu("focus_sound", sound_name(&s.focus_sound))),
            (I_NOTE, "休息结束铃声", "一段休息结束时播放", Ctl::Menu("break_sound", sound_name(&s.break_sound))),
        ]),
        ("一般", vec![
            ("\u{E790}", "应用主题", "选择界面颜色", Ctl::Menu("theme", theme)),
            (I_X, "关闭窗口后继续运行", "留在任务栏右侧的托盘里，闹钟和倒计时照常提醒", Ctl::Flag("close_to_tray", s.close_to_tray)),
            ("\u{E7E8}", "开机自动启动", "登录 Windows 后在托盘里启动", Ctl::Auto(st.autostart)),
        ]),
        ("联动与 AI", vec![
            ("\u{E71B}", "允许其他程序访问", api_note, Ctl::Flag("api", s.api)),
            ("\u{E99A}", "接入 AI 助手", "复制 MCP 配置，粘贴到 Claude、Codex 等 AI 工具里", Ctl::Btn(I_COPY, "复制配置", Act::CopyMcp)),
            ("\u{F12B}", "数据文件夹", "所有数据只存在本机", Ctl::Btn(I_LINK, "打开", Act::OpenData)),
        ]),
        ("关于", vec![("i", concat!("ClockCola ", env!("CARGO_PKG_VERSION")), "世界地图数据：Natural Earth（公有领域）", Ctl::None)]),
    ];
    for (title, rows) in groups {
        ui.bold(r(c.x, y, c.w, 24.0), title, 14.0, th.t1, Align::Left);
        y += 32.0;
        for (code, name, note, ctl) in rows {
            let q = r(c.x, y, c.w, 68.0);
            ui.card(q, false);
            match code {
                "" => ui.hourglass(q.x + 28.0, q.cy(), th.t1),
                "f" => ui.focus_icon(q.x + 28.0, q.cy(), th.t1),
                "i" => ui.app_icon(q.x + 16.0, q.cy() - 12.0, 24.0, st.icon),
                _ => ui.icon(r(q.x + 16.0, q.y, 24.0, q.h), code, 18.0, th.t1),
            }
            let cw = match ctl { Ctl::Flag(..) | Ctl::Auto(_) => 90.0, Ctl::None => 10.0, _ => 164.0 };
            let tw = q.w - 58.0 - cw - 20.0;
            ui.text(r(q.x + 58.0, q.y + 13.0, tw, 22.0), name, 14.0, th.t1, Align::Left);
            ui.text(r(q.x + 58.0, q.y + 35.0, tw, 20.0), note, 12.0, th.t2, Align::Left);
            let rx = q.right() - 16.0;
            match ctl {
                Ctl::Flag(_, on) | Ctl::Auto(on) => {
                    ui.text(r(rx - 78.0, q.y, 30.0, q.h), if on { "开" } else { "关" }, 14.0, th.t1, Align::Right);
                    let act = if let Ctl::Flag(k, _) = ctl { Act::SetFlag(k) } else { Act::Autostart };
                    ui.toggle(rx - 40.0, q.cy(), on, act);
                }
                Ctl::Num(k, v, step) => {
                    let b = r(rx - 152.0, q.cy() - 16.0, 152.0, 32.0);
                    ui.fill(b, 4.0, th.ctl);
                    let edit = st.num_edit.as_ref().filter(|n| n.0 == k);
                    ui.text(r(b.x + 36.0, b.y, 80.0, 32.0), edit.map_or(&v.to_string(), |n| &n.1), 14.0, th.t1, Align::Center);
                    ui.icon_btn(r(b.x, b.y, 36.0, 32.0), "\u{E738}", Act::SetStep(k, -step));
                    ui.icon_btn(r(b.right() - 36.0, b.y, 36.0, 32.0), I_ADD, Act::SetStep(k, step));
                    let f = r(b.x + 36.0, b.y, 80.0, 32.0);
                    if edit.is_some() {
                        ui.stroke(f, 4.0, 2.0, th.accent);
                    } else if ui.hot(&Act::SetNum(k)) {
                        ui.stroke(f, 4.0, 1.0, th.t3);
                    }
                    ui.hit(f, Act::SetNum(k));
                }
                Ctl::Menu(k, v) => ui.combo(r(rx - 152.0, q.cy() - 16.0, 152.0, 32.0), v, Act::SetMenu(k)),
                Ctl::Btn(code, l, act) => ui.btn(r(rx - 124.0, q.cy() - 16.0, 124.0, 32.0), code, l, false, act),
                Ctl::None => {}
            }
            y += 73.0;
        }
        y += 20.0;
    }
    y - c.y
}

// ---------- 对话框与弹出菜单 ----------

fn dialog(st: &State, ui: &mut Ui, d: &Dlg) {
    let th = ui.th;
    let full = ui.r_full();
    ui.fill(full, 0.0, if th.dark { 0x99000000 } else { 0x4d000000 });
    ui.hit_with(full, Act::Block, false, 0.0);
    let (title, w, h): (&str, f32, f32) = match d.kind {
        DlgKind::Timer(None) => ("新建计时器", 336.0, 394.0),
        DlgKind::Timer(_) => ("编辑计时器", 336.0, 394.0),
        DlgKind::Deadline(None) => ("添加截止时间", 440.0, 394.0),
        DlgKind::Deadline(_) => ("编辑截止时间", 440.0, 394.0),
        DlgKind::Alarm(None) => ("新建闹钟", 320.0, 588.0),
        DlgKind::Alarm(_) => ("编辑闹钟", 320.0, 588.0),
        DlgKind::Goal => ("每日专注目标", 320.0, 330.0),
        DlgKind::City => ("添加城市", 360.0, 440.0),
        DlgKind::Task => ("添加任务", 360.0, 210.0),
    };
    let q = R::mid(ui.w / 2.0, (ui.h / 2.0).max(h / 2.0 + 4.0), w.min(ui.w - 8.0), h);
    ui.fill(q, 8.0, th.dlg);
    ui.stroke(q, 8.0, 1.0, th.line);
    let (x, iw) = (q.x + 24.0, q.w - 48.0);
    ui.bold(r(x, q.y + 22.0, iw, 32.0), title, 19.0, th.t1, Align::Left);
    let mut y = q.y + 70.0;

    if !d.nums.is_empty() {
        let seps: &[&str] = match d.kind { DlgKind::Deadline(_) => &["/", "/", " ", ":"], _ => &[":", ":"] };
        let names: &[&str] = match d.kind { DlgKind::Deadline(_) => &["年", "月", "日", "时", "分"], _ => &["小时", "分钟", "秒"] };
        let n = d.nums.len();
        let cell = if n == 5 { 66.0 } else { 72.0 };
        let gap = if n == 3 { 32.0 } else if n == 5 { 13.0 } else { 48.0 };
        let total = cell * n as f32 + gap * (n - 1) as f32;
        let bx = r(x, y + 32.0, iw, 80.0);
        ui.stroke(bx, 4.0, 1.0, th.line);
        ui.fill(r(bx.x, bx.bottom() - 2.0, bx.w, 2.0), 0.0, th.accent);
        for (i, v) in d.nums.iter().enumerate() {
            let c = r(q.cx() - total / 2.0 + i as f32 * (cell + gap), bx.y + 4.0, cell, 72.0);
            let cur = d.cur == i;
            if cur {
                ui.fill(c, 4.0, th.ctl);
                ui.stroke(c, 4.0, 2.0, th.t1);
            }
            let s = if n == 5 && i == 0 { v.to_string() } else { format!("{v:02}") };
            let size = match (n, s.len()) { (5, 4..) => 24.0, (5, _) => 28.0, (_, 4..) => 29.0, _ => 36.0 };
            ui.num(r(c.x, c.y - 4.0, c.w, c.h - 6.0), &s, size, if cur { th.t1 } else { th.t2 }, Align::Center);
            ui.text(r(c.x, c.bottom() - 21.0, c.w, 16.0), names[i], 11.0, th.t3, Align::Center);
            ui.hit(c, Act::DlgNum(i));
            ui.icon_btn(R::mid(c.cx(), y + 14.0, 36.0, 28.0), I_UP, Act::DlgStep(i, 1));
            ui.icon_btn(R::mid(c.cx(), bx.bottom() + 18.0, 36.0, 28.0), I_DOWN, Act::DlgStep(i, -1));
            if i + 1 < n {
                ui.num(r(c.right(), c.y - 6.0, gap, c.h - 6.0), seps[i], 26.0, th.t2, Align::Center);
            }
        }
        y += 172.0;
    }
    // 文本框：底框自己画，输入部分是系统控件（支持输入法）
    if d.kind != DlgKind::Goal {
        let ic = match d.kind { DlgKind::City => "\u{E721}", _ => I_NAME };
        ui.icon(r(x, y, 18.0, 32.0), ic, 16.0, th.t1);
        let f = r(x + 24.0, y, iw - 24.0, 32.0);
        ui.fill(f, 4.0, th.ctl);
        ui.fill(r(f.x, f.bottom() - 1.0, f.w, 1.0), 0.0, th.t3);
        let inner = r(f.x + 10.0, f.y + 6.0, f.w - 20.0, 20.0);
        ui.edit = Some(inner);
        ui.text(inner, &d.text, 14.0, th.t1, Align::Left);
        y += 52.0;
    }
    match d.kind {
        DlgKind::Alarm(_) => {
            ui.checkbox(x, y + 12.0, "重复", d.repeat, Act::DlgRepeat);
            for i in 0..7u8 {
                let o = R::mid(x + 16.0 + i as f32 * 40.0, y + 54.0, 32.0, 32.0);
                let on = d.repeat && d.days >> i & 1 == 1;
                if on {
                    ui.fill(o, 16.0, th.accent);
                } else {
                    ui.stroke(o, 16.0, 1.0, if d.repeat { th.accent } else { th.track });
                }
                let c = if on { th.on_accent } else if d.repeat { th.accent } else { th.t3 };
                ui.text(o, WEEK[i as usize], 12.0, c, Align::Center);
                ui.hit_with(o, Act::DlgDay(i), true, 16.0);
            }
            y += 92.0;
            ui.icon(r(x, y, 18.0, 32.0), I_NOTE, 16.0, th.t1);
            ui.combo(r(x + 24.0, y, iw - 24.0, 32.0), sound_name(&d.sound), Act::DlgSound);
            y += 48.0;
            ui.icon(r(x, y, 18.0, 32.0), I_SNOOZE, 16.0, th.t1);
            ui.combo(r(x + 24.0, y, iw - 24.0, 32.0), &snooze_label(d.snooze), Act::DlgSnooze);
        }
        DlgKind::City => {
            let list = r(x, y - 8.0, iw, q.bottom() - y - 58.0);
            ui.clipped(list, |ui| {
                for (i, c) in st.city_results().iter().enumerate() {
                    let c_y = list.y + i as f32 * 36.0 - d.scroll;
                    if c_y + 36.0 < list.y || c_y > list.bottom() {
                        continue;
                    }
                    let o = r(list.x, c_y, list.w, 34.0);
                    let act = Act::PickCity(c.key);
                    if ui.hot(&act) {
                        ui.fill(o, 4.0, th.ctl_hot);
                    }
                    ui.text(r(o.x + 10.0, o.y, 150.0, 34.0), c.name, 14.0, th.t1, Align::Left);
                    ui.text(r(o.x + 150.0, o.y, o.w - 160.0, 34.0), c.country, 12.0, th.t2, Align::Right);
                    ui.hit(o, act);
                }
            });
        }
        _ => {}
    }
    let by = q.bottom() - 56.0;
    if !d.err.is_empty() {
        ui.text(r(x, by - 30.0, iw, 22.0), &d.err, 12.0, th.danger, Align::Left);
    }
    if d.kind == DlgKind::City {
        ui.btn(r(x, by, iw, 33.0), I_X, "取消", false, Act::DlgCancel);
        return;
    }
    let bw = (iw - 8.0) / 2.0;
    ui.btn(r(x, by, bw, 33.0), I_SAVE, "保存", true, Act::DlgOk);
    ui.btn(r(x + bw + 8.0, by, bw, 33.0), I_X, "取消", false, Act::DlgCancel);
}
pub fn snooze_label(m: u32) -> String {
    if m == 0 { "不允许推迟".into() } else { format!("推迟 {m} 分钟") }
}
fn flyout(ui: &mut Ui, f: &Fly) {
    let th = ui.th;
    let full = ui.r_full();
    ui.hit_with(full, Act::Dismiss, false, 0.0);
    let h = (f.items.len() as f32 * 34.0 + 8.0).min(ui.h - 60.0).min(320.0);
    let w = f.at.w.max(140.0);
    let y = if f.at.bottom() + h + 6.0 < ui.h { f.at.bottom() + 2.0 } else { (f.at.y - h - 2.0).max(4.0) };
    let q = r(f.at.x.min(ui.w - w - 6.0), y, w, h);
    ui.fill(q, 6.0, th.dlg);
    ui.stroke(q, 6.0, 1.0, lerp(th.line, th.t3, 0.4));
    ui.clipped(q.inset(4.0), |ui| {
        for (i, (label, act, on)) in f.items.iter().enumerate() {
            let o = r(q.x + 4.0, q.y + 4.0 + i as f32 * 34.0 - f.scroll, w - 8.0, 32.0);
            if *on || ui.hot(act) {
                ui.fill(o, 4.0, if ui.hot(act) { th.ctl_hot } else { th.ctl });
            }
            if *on {
                ui.fill(r(o.x, o.cy() - 8.0, 3.0, 16.0), 1.5, th.accent);
            }
            ui.text(r(o.x + 12.0, o.y, o.w - 16.0, o.h), label, 14.0, th.t1, Align::Left);
            ui.hit(o, act.clone());
        }
    });
}

// ---------- 到点提醒弹窗 ----------

pub const RING_W: f32 = 364.0;
pub const RING_H: f32 = 142.0;
pub const RING_MAX: usize = 3;
pub fn ring_popup(st: &State, ui: &mut Ui) {
    let th = ui.th;
    // 最新的在最上面，最多显示 3 条
    for (n, i) in (0..st.rings.len()).rev().take(RING_MAX).enumerate() {
        let k = &st.rings[i].ring;
        let q = r(0.0, n as f32 * RING_H, RING_W, RING_H);
        ui.fill(q, 0.0, th.dlg);
        if n > 0 {
            ui.fill(r(0.0, q.y, RING_W, 1.0), 0.0, th.line);
        }
        ui.app_icon(16.0, q.y + 14.0, 16.0, st.icon);
        let kind = match k.kind { RingKind::Timer(_) => "倒计时", RingKind::Task(_) => "任务截止", RingKind::Alarm(_) => "闹钟", RingKind::Focus => "专注时段" };
        ui.text(r(40.0, q.y + 11.0, 200.0, 22.0), kind, 12.0, th.t2, Align::Left);
        ui.bold(r(16.0, q.y + 40.0, RING_W - 32.0, 26.0), &k.title, 16.0, th.t1, Align::Left);
        ui.text(r(16.0, q.y + 66.0, RING_W - 32.0, 22.0), &k.body, 13.0, th.t2, Align::Left);
        let b = r(16.0, q.y + 97.0, RING_W - 32.0, 32.0);
        if k.snooze_min > 0 {
            let bw = (b.w - 8.0) / 2.0;
            ui.btn(r(b.x, b.y, bw, 32.0), "", &snooze_label(k.snooze_min), false, Act::RingSnooze(i));
            ui.btn(r(b.x + bw + 8.0, b.y, bw, 32.0), "", "关闭", true, Act::RingClose(i));
        } else {
            ui.btn(b, "", if k.sticky { "关闭" } else { "知道了" }, k.sticky, Act::RingClose(i));
        }
    }
}
