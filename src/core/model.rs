//! 存盘的数据结构。新增字段一律带默认值，旧版 state.json 才能继续读取。
use super::time::MIN;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = u64;
/// ClockCola 自己建立的任务所用的来源名；外部应用（如将来的待办软件）用自己的名字。
pub const LOCAL: &str = "local";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Run {
    Idle,
    Running { end_at: i64 },
    Paused { left: i64 },
    Done,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Timer {
    pub id: Id,
    pub name: String,
    pub duration: i64,
    pub run: Run,
}
impl Timer {
    pub fn left(&self, now: i64) -> i64 {
        match self.run {
            Run::Idle => self.duration,
            Run::Running { end_at } => (end_at - now).max(0),
            Run::Paused { left } => left,
            Run::Done => 0,
        }
    }
}

/// 任务。有截止时间且未完成的会出现在倒计时列表里。
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Task {
    pub id: Id,
    /// 来自哪个应用
    pub source: String,
    /// 在来源应用里的标识；(source, ext) 唯一
    pub ext: String,
    pub title: String,
    pub due: Option<i64>,
    pub done: bool,
    /// 点击后跳回来源应用的链接
    pub url: String,
    pub created: i64,
    /// 到期提醒已经发过
    pub notified: bool,
    /// 专注时段累计花在它上面的毫秒数
    pub focus_ms: i64,
}
impl Default for Task {
    fn default() -> Self {
        Task {
            id: 0, source: LOCAL.into(), ext: String::new(), title: String::new(), due: None,
            done: false, url: String::new(), created: 0, notified: false, focus_ms: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Alarm {
    pub id: Id,
    pub name: String,
    pub hour: u32,
    pub minute: u32,
    /// 位 0 = 周日 … 位 6 = 周六；0 表示只响一次
    pub days: u8,
    pub sound: String,
    /// 0 表示不允许推迟
    pub snooze_min: u32,
    pub enabled: bool,
    pub next: Option<i64>,
    /// 推迟到的时刻，与 next 分开记，推迟不影响下一次重复
    pub snooze: Option<i64>,
}
impl Default for Alarm {
    fn default() -> Self {
        Alarm {
            id: 0, name: "闹钟".into(), hour: 7, minute: 0, days: 0, sound: "Alarm01".into(),
            snooze_min: 10, enabled: true, next: None, snooze: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Stopwatch {
    pub since: Option<i64>,
    pub acc: i64,
    /// 每次计次时的总用时
    pub laps: Vec<i64>,
}
impl Stopwatch {
    pub fn elapsed(&self, now: i64) -> i64 {
        self.acc + self.since.map_or(0, |s| (now - s).max(0))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Focus,
    Break,
    LongBreak,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct FocusRun {
    pub plan: Vec<(Phase, i64)>,
    pub idx: usize,
    pub run: Run,
    pub task: Option<Id>,
    /// 当前这一段里已经记入历史的毫秒数
    pub credited: i64,
}
impl FocusRun {
    pub fn left(&self, now: i64) -> i64 {
        match self.run {
            Run::Running { end_at } => (end_at - now).max(0),
            Run::Paused { left } => left,
            _ => 0,
        }
    }
    pub fn seg(&self) -> (Phase, i64) {
        self.plan[self.idx]
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Focus {
    pub total_min: i64,
    pub skip_breaks: bool,
    /// 开始前选中的任务
    pub task: Option<Id>,
    pub run: Option<FocusRun>,
}
impl Default for Focus {
    fn default() -> Self {
        Focus { total_min: 60, skip_breaks: false, task: None, run: None }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// system / light / dark
    pub theme: String,
    /// 单个计时器允许的最大小时数
    pub max_hours: i64,
    /// list / grid
    pub countdown_view: String,
    pub close_to_tray: bool,
    pub focus_min: i64,
    pub break_min: i64,
    pub long_break_min: i64,
    /// 每几段专注后长休息；0 表示不用长休息
    pub long_break_every: i64,
    pub goal_min: i64,
    /// 铃声名；空字符串表示静音
    pub timer_sound: String,
    pub focus_sound: String,
    pub break_sound: String,
    /// 是否允许命令行、AI 和其他应用通过本机管道访问
    pub api: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(), max_hours: 200, countdown_view: "list".into(), close_to_tray: true,
            focus_min: 25, break_min: 5, long_break_min: 15, long_break_every: 4, goal_min: 60,
            timer_sound: "Alarm01".into(), focus_sound: "Alarm05".into(), break_sound: "Alarm03".into(),
            api: true,
        }
    }
}
/// 设置里“最大小时数”本身的上限（约 1 年），防止误输入。
pub const MAX_HOURS_CAP: i64 = 9999;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Data {
    pub version: u32,
    pub next_id: Id,
    pub settings: Settings,
    pub timers: Vec<Timer>,
    pub tasks: Vec<Task>,
    /// 倒计时列表的显示顺序，计时器与任务混排
    pub order: Vec<Id>,
    pub alarms: Vec<Alarm>,
    pub stopwatch: Stopwatch,
    /// 城市标识（cities.rs 的 key）
    pub cities: Vec<String>,
    pub focus: Focus,
    /// 日期 → 当天专注毫秒数
    pub history: BTreeMap<String, i64>,
    /// 窗口位置：x, y, 宽, 高（物理像素）, 是否最大化
    pub window: Option<(i32, i32, i32, i32, bool)>,
}

impl Data {
    pub fn first_run() -> Data {
        let mut d = Data { version: 1, next_id: 1, cities: vec!["Beijing".into()], ..Default::default() };
        for m in [1, 3, 5, 10] {
            let id = d.next_id;
            d.next_id += 1;
            d.timers.push(Timer { id, name: format!("{m} 分钟"), duration: m * MIN, run: Run::Idle });
            d.order.push(id);
        }
        d
    }
}

/// 可选铃声：(标识, 显示名)。文件在 C:\Windows\Media\<标识>.wav。
pub const SOUNDS: &[(&str, &str)] = &[
    ("", "静音"),
    ("Alarm01", "钟声"), ("Alarm02", "木琴"), ("Alarm03", "和弦"), ("Alarm04", "点击"),
    ("Alarm05", "急促"), ("Alarm06", "跳跃"), ("Alarm07", "上行"), ("Alarm08", "下行"),
    ("Alarm09", "回弹"), ("Alarm10", "回声"),
    ("Ring01", "铃声 1"), ("Ring02", "铃声 2"), ("Ring03", "铃声 3"), ("Ring04", "铃声 4"),
    ("Ring05", "铃声 5"), ("Ring06", "铃声 6"), ("Ring07", "铃声 7"), ("Ring08", "铃声 8"),
    ("Ring09", "铃声 9"), ("Ring10", "铃声 10"),
];
pub fn sound_name(id: &str) -> &'static str {
    SOUNDS.iter().find(|s| s.0 == id).map_or("未知", |s| s.1)
}
