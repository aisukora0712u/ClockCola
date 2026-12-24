//! 界面状态，以及不涉及 Windows 接口的界面逻辑（对话框、拖拽、弹出菜单）。
use super::ui::*;
use clockcola::core::cities::{self, City};
use clockcola::core::model::*;
use clockcola::core::store::*;
use clockcola::core::time::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DlgKind {
    Timer(Option<Id>),
    Deadline(Option<Id>),
    Alarm(Option<Id>),
    Goal,
    City,
    Task,
}
#[derive(Clone, Debug)]
pub struct Dlg {
    pub kind: DlgKind,
    /// 数字格：计时器=时分秒；截止时间=年月日时分；闹钟与目标=时分
    pub nums: Vec<i32>,
    pub cur: usize,
    /// 当前格已经键入的位数；0 表示下一次键入会重新开始
    pub typed: u32,
    pub text: String,
    pub repeat: bool,
    pub days: u8,
    pub sound: String,
    pub snooze: u32,
    pub err: String,
    /// 城市检索结果的滚动位置
    pub scroll: f32,
}
pub struct Fly {
    pub at: R,
    pub items: Vec<(String, Act, bool)>,
    pub scroll: f32,
}
/// 正在显示的提醒
pub struct Live {
    pub ring: Ring,
    /// 自动消失的时刻
    pub until: i64,
    /// 停止响铃的时刻（弹窗仍留着）
    pub quiet: i64,
}
pub struct Drag {
    pub id: Id,
    /// 按下点相对卡片左上角的偏移
    pub grab: (f32, f32),
    pub start: (f32, f32),
    pub to: usize,
    /// 移动超过几个像素才算拖拽，否则是点击
    pub live: bool,
}

pub struct State {
    pub store: Store,
    pub now: i64,
    pub page: Page,
    pub scroll: f32,
    pub content_h: f32,
    pub view_h: f32,
    pub nav_open: bool,
    pub edit_mode: bool,
    pub expanded: Option<Target>,
    pub compact: Option<Target>,
    pub compare: bool,
    pub dlg: Option<Dlg>,
    pub fly: Option<Fly>,
    pub num_edit: Option<(&'static str, String)>,
    pub drag: Option<Drag>,
    pub mouse: (f32, f32),
    pub maximized: bool,
    pub active: bool,
    pub autostart: bool,
    pub rings: Vec<Live>,
    /// 底部的短提示和它消失的时刻
    pub toast: Option<(String, i64)>,
    pub icon: usize,
    /// 管道没能启动时的原因
    pub api_err: String,
}

pub const PAD: f32 = 14.0;

impl State {
    pub fn new(store: Store) -> State {
        State {
            store, now: now_ms(), page: Page::Countdown, scroll: 0.0, content_h: 0.0, view_h: 0.0, nav_open: false,
            edit_mode: false, expanded: None, compact: None, compare: false, dlg: None, fly: None, num_edit: None,
            drag: None, mouse: (-1.0, -1.0), maximized: false, active: true, autostart: false, rings: vec![],
            toast: None, icon: 0, api_err: String::new(),
        }
    }
    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), self.now + 3500));
    }
    pub fn list_view(&self) -> bool {
        self.store.d.settings.countdown_view == "list"
    }

    // ---------- 倒计时排布与拖拽 ----------

    /// 每一项的位置（未减去滚动）。`x`、`w` 是内容区左缘和可用宽度。
    pub fn slots(&self, n: usize, x: f32, w: f32) -> Vec<R> {
        if self.list_view() {
            return (0..n).map(|i| r(x, i as f32 * 70.0, w, 64.0)).collect();
        }
        let cols = (((w + PAD) / (299.0 + PAD)) as usize).max(1);
        let cw = (w - PAD * (cols - 1) as f32) / cols as f32;
        (0..n).map(|i| r(x + (i % cols) as f32 * (cw + PAD), (i / cols) as f32 * (322.0 + PAD), cw, 322.0)).collect()
    }
    /// 当前显示顺序；拖拽中把被拖的项放到预定落点
    pub fn shown(&self) -> Vec<Id> {
        let mut v = self.store.countdowns();
        if let Some(d) = self.drag.as_ref().filter(|d| d.live) {
            v.retain(|&i| i != d.id);
            v.insert(d.to.min(v.len()), d.id);
        }
        v
    }

    // ---------- 数字输入 ----------

    pub fn num_range(&self, k: DlgKind, i: usize) -> (i32, i32) {
        match (k, i) {
            (DlgKind::Timer(_), 0) => (0, self.store.d.settings.max_hours as i32),
            (DlgKind::Alarm(_), 0) | (DlgKind::Deadline(_), 3) => (0, 23),
            (DlgKind::Goal, 0) => (0, 23),
            (DlgKind::Deadline(_), 0) => (2000, 2999),
            (DlgKind::Deadline(_), 1) => (1, 12),
            (DlgKind::Deadline(_), 2) => (1, 31),
            _ => (0, 59),
        }
    }
    pub fn step_num(&mut self, i: usize, by: i32) {
        let Some(k) = self.dlg.as_ref().map(|d| d.kind) else { return };
        let (lo, hi) = self.num_range(k, i);
        let d = self.dlg.as_mut().unwrap();
        // 到头后回绕，与微软时钟一致
        let n = hi - lo + 1;
        d.nums[i] = lo + (d.nums[i] - lo + by).rem_euclid(n);
        (d.cur, d.typed) = (i, 0);
        d.err.clear();
        self.fix_day();
    }
    pub fn type_digit(&mut self, c: u32) {
        let Some((k, cur)) = self.dlg.as_ref().map(|d| (d.kind, d.cur)) else { return };
        if cur >= self.dlg.as_ref().unwrap().nums.len() {
            return;
        }
        let (_, hi) = self.num_range(k, cur);
        let d = self.dlg.as_mut().unwrap();
        d.err.clear();
        let v = if d.typed == 0 { c as i32 } else { d.nums[cur] * 10 + c as i32 };
        if v > hi {
            (d.nums[cur], d.typed) = (c as i32, 1);
        } else {
            (d.nums[cur], d.typed) = (v, d.typed + 1);
        }
        // 两位的格子填满后自动跳到下一格
        if hi < 100 && d.typed >= 2 && cur + 1 < d.nums.len() {
            self.leave_num();
            let d = self.dlg.as_mut().unwrap();
            (d.cur, d.typed) = (cur + 1, 0);
        }
    }
    /// 离开一格时把小于下限的值（如 0 月）拉回范围
    pub fn leave_num(&mut self) {
        let Some((k, cur)) = self.dlg.as_ref().map(|d| (d.kind, d.cur)) else { return };
        let (lo, hi) = self.num_range(k, cur);
        let d = self.dlg.as_mut().unwrap();
        if let Some(v) = d.nums.get_mut(cur) {
            *v = (*v).clamp(lo, hi);
        }
        d.typed = 0;
        self.fix_day();
    }
    fn fix_day(&mut self) {
        if let Some(Dlg { kind: DlgKind::Deadline(_), nums, .. }) = &mut self.dlg {
            if (1..=12).contains(&nums[1]) {
                nums[2] = nums[2].min(days_in_month(nums[0], nums[1] as u32) as i32);
            }
        }
    }

    // ---------- 对话框 ----------

    pub fn open_dlg(&mut self, kind: DlgKind) {
        let mut d = Dlg {
            kind, nums: vec![], cur: 0, typed: 0, text: String::new(), repeat: false, days: 0x7f,
            sound: "Alarm01".into(), snooze: 10, err: String::new(), scroll: 0.0,
        };
        let split = |ms: i64| vec![(ms / HOUR) as i32, (ms / MIN % 60) as i32, (ms / SEC % 60) as i32];
        match kind {
            DlgKind::Timer(None) => {
                d.nums = vec![0, 0, 0];
                d.text = self.store.next_timer_name();
            }
            DlgKind::Timer(Some(i)) => {
                let Some(t) = self.store.timer(i) else { return };
                d.nums = split(t.duration);
                d.text = t.name.clone();
            }
            DlgKind::Deadline(i) => {
                let t = i.and_then(|i| self.store.task(i));
                let c = local(t.and_then(|t| t.due).unwrap_or(self.now + DAY), None);
                d.nums = vec![c.y, c.mo as i32, c.d as i32, c.h as i32, if t.is_some() { c.mi as i32 } else { 0 }];
                d.cur = 1;
                d.text = t.map_or(String::new(), |t| t.title.clone());
            }
            DlgKind::Alarm(i) => {
                let a = i.and_then(|i| self.store.alarm(i).ok()).cloned().unwrap_or(Alarm {
                    name: (1..).map(|n| format!("闹钟 ({n})")).find(|n| self.store.d.alarms.iter().all(|a| &a.name != n)).unwrap(),
                    ..Default::default()
                });
                d.nums = vec![a.hour as i32, a.minute as i32];
                d.repeat = a.days != 0;
                d.days = if a.days != 0 { a.days } else { 0x7f };
                (d.text, d.sound, d.snooze) = (a.name, a.sound, a.snooze_min);
            }
            DlgKind::Goal => {
                let g = self.store.d.settings.goal_min;
                d.nums = vec![(g / 60) as i32, (g % 60) as i32];
            }
            DlgKind::City | DlgKind::Task => {}
        }
        self.fly = None;
        self.dlg = Some(d);
    }
    /// 保存对话框。出错时把原因写在对话框里，不关闭。
    pub fn save_dlg(&mut self) {
        self.leave_num();
        let Some(d) = self.dlg.clone() else { return };
        let n = |i: usize| d.nums[i] as i64;
        let now = self.now;
        let res: Result<(), String> = match d.kind {
            DlgKind::Timer(id) => {
                let ms = n(0) * HOUR + n(1) * MIN + n(2) * SEC;
                match id {
                    None => self.store.add_timer(&d.text, ms).map(|_| ()),
                    Some(i) => self.store.edit_timer(i, Some(&d.text), Some(ms)),
                }
            }
            DlgKind::Deadline(id) => {
                let due = Civil { y: d.nums[0], mo: d.nums[1] as u32, d: d.nums[2] as u32, h: d.nums[3] as u32, mi: d.nums[4] as u32, s: 0 };
                let base = id.and_then(|i| self.store.task(i)).cloned().unwrap_or_default();
                if due.valid() {
                    self.store.upsert_task(Task { title: d.text.trim().into(), due: Some(to_utc(&due)), ..base }, now).map(|_| ())
                } else {
                    Err("日期不正确".into())
                }
            }
            DlgKind::Alarm(id) => {
                let base = id.and_then(|i| self.store.alarm(i).ok()).cloned().unwrap_or_default();
                if d.repeat && d.days == 0 {
                    Err("请至少选一天，或取消重复".into())
                } else {
                    self.store.put_alarm(Alarm {
                        id: id.unwrap_or(0), name: d.text.clone(), hour: d.nums[0] as u32, minute: d.nums[1] as u32,
                        days: if d.repeat { d.days } else { 0 }, sound: d.sound.clone(), snooze_min: d.snooze, enabled: true, ..base
                    }, now).map(|_| ())
                }
            }
            DlgKind::Goal => {
                let g = n(0) * 60 + n(1);
                clockcola::core::api::set_setting(&mut self.store.d.settings, "goal_min", &g.into())
                    .map(|_| self.store.dirty = true)
                    .map_err(|_| "目标至少 5 分钟".into())
            }
            DlgKind::Task => self.store.upsert_task(Task { title: d.text.trim().into(), ..Default::default() }, now).map(|_| ()),
            DlgKind::City => match self.city_results().first() {
                Some(c) => {
                    self.add_city(c.key);
                    Ok(())
                }
                None => Err("没有找到这个城市".into()),
            },
        };
        match res {
            Ok(()) => self.dlg = None,
            Err(e) => {
                if let Some(d) = &mut self.dlg {
                    d.err = e;
                }
            }
        }
    }
    pub fn city_results(&self) -> Vec<&'static City> {
        cities::search(self.dlg.as_ref().map_or("", |d| &d.text))
    }
    pub fn add_city(&mut self, key: &str) {
        if !self.store.d.cities.iter().any(|k| k == key) {
            self.store.d.cities.push(key.into());
            self.store.dirty = true;
        }
    }
}
