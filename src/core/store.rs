//! 计时引擎：持有全部数据，界面与外部接口都只通过这里的方法改动。
//! 不启动线程、不读时钟：当前时刻由调用方传入，便于测试。
use super::model::*;
use super::time::*;
use serde_json::{json, Value};
use std::path::PathBuf;

/// 晚于预定时间这么久才发现（睡眠、关机、程序没开），就按“错过”处理，不再响铃。
const LATE: i64 = 10 * MIN;

#[derive(Clone, PartialEq, Debug)]
pub enum RingKind {
    Timer(Id),
    Task(Id),
    Alarm(Id),
    Focus,
}
/// 需要弹窗（并响铃）提醒用户的事。
#[derive(Clone, PartialEq, Debug)]
pub struct Ring {
    pub kind: RingKind,
    pub title: String,
    pub body: String,
    pub sound: String,
    /// true：循环响到用户处理；false：响一遍，弹窗自动消失
    pub sticky: bool,
    pub snooze_min: u32,
}
/// 发生的事。`kind` 与 `data` 会广播给订阅者。
#[derive(Clone, Debug)]
pub struct Event {
    pub kind: &'static str,
    pub data: Value,
    pub ring: Option<Ring>,
}

#[derive(Default)]
pub struct Store {
    pub d: Data,
    pub events: Vec<Event>,
    pub dirty: bool,
    path: Option<PathBuf>,
    /// 上次核对时的 (系统时间, 开机计时)，用来发现用户改了系统时间
    clock: Option<(i64, i64)>,
}

pub type Res<T> = Result<T, String>;

impl Store {
    pub fn new(d: Data) -> Store {
        Store { d, ..Default::default() }
    }

    // ---------- 存盘 ----------

    /// 读取数据；文件损坏时改名保留，不覆盖。返回给用户看的提示。
    pub fn load(path: PathBuf) -> (Store, Option<String>) {
        let mut note = None;
        let d = match std::fs::read(&path) {
            Err(_) => Data::first_run(),
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                let bad = path.with_extension(format!("damaged-{}.json", now_ms()));
                let _ = std::fs::rename(&path, &bad);
                note = Some(format!("数据文件无法读取，已改名保留为 {}（{e}）", bad.display()));
                Data::first_run()
            }),
        };
        (Store { d, path: Some(path), ..Default::default() }, note)
    }
    /// 先写临时文件再替换，写到一半断电也不会丢旧数据。
    pub fn save(&mut self) -> std::io::Result<()> {
        self.dirty = false;
        let Some(p) = &self.path else { return Ok(()) };
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.d)?)?;
        std::fs::rename(&tmp, p)
    }

    fn new_id(&mut self) -> Id {
        self.d.next_id += 1;
        self.d.next_id - 1
    }
    fn emit(&mut self, kind: &'static str, data: Value, ring: Option<Ring>) {
        self.dirty = true;
        self.events.push(Event { kind, data, ring });
    }

    // ---------- 倒计时列表（计时器与带截止时间的任务混排） ----------

    pub fn timer(&self, id: Id) -> Option<&Timer> {
        self.d.timers.iter().find(|t| t.id == id)
    }
    fn timer_mut(&mut self, id: Id) -> Res<&mut Timer> {
        self.d.timers.iter_mut().find(|t| t.id == id).ok_or(format!("没有编号为 {id} 的计时器"))
    }
    pub fn task(&self, id: Id) -> Option<&Task> {
        self.d.tasks.iter().find(|t| t.id == id)
    }
    /// 列表里实际显示的编号，按用户排定的顺序。
    pub fn countdowns(&self) -> Vec<Id> {
        let shown = |id: Id| self.timer(id).is_some() || self.task(id).is_some_and(|t| t.due.is_some() && !t.done);
        self.d.order.iter().copied().filter(|&i| shown(i)).collect()
    }
    /// 把一项移到显示列表的第 `to` 位。
    pub fn move_countdown(&mut self, id: Id, to: usize) -> Res<()> {
        let vis = self.countdowns();
        let from = vis.iter().position(|&i| i == id).ok_or(format!("倒计时列表里没有编号 {id}"))?;
        let to = to.min(vis.len() - 1);
        if from == to {
            return Ok(());
        }
        // 以目标位置上的可见项为锚，隐藏项（无截止时间或已完成的任务）保持原位
        let anchor = vis[to];
        self.d.order.retain(|&i| i != id);
        let at = self.d.order.iter().position(|&i| i == anchor).unwrap() + (to > from) as usize;
        self.d.order.insert(at, id);
        self.emit("countdown.moved", json!({"id": id, "index": to}), None);
        Ok(())
    }

    // ---------- 计时器 ----------

    pub fn check_duration(&self, ms: i64) -> Res<()> {
        let max = self.d.settings.max_hours;
        if ms < SEC {
            Err("时长至少 1 秒".into())
        } else if ms > max * HOUR {
            Err(format!("时长超过上限 {max} 小时，可在设置里调整"))
        } else {
            Ok(())
        }
    }
    pub fn next_timer_name(&self) -> String {
        (1..).map(|i| format!("计时器 ({i})")).find(|n| self.d.timers.iter().all(|t| &t.name != n)).unwrap()
    }
    pub fn add_timer(&mut self, name: &str, ms: i64) -> Res<Id> {
        self.check_duration(ms)?;
        let name = if name.trim().is_empty() { self.next_timer_name() } else { name.trim().to_string() };
        let id = self.new_id();
        self.d.timers.push(Timer { id, name, duration: ms, run: Run::Idle });
        self.d.order.push(id);
        self.emit("timer.created", json!({"id": id}), None);
        Ok(id)
    }
    /// 改时长会让计时器回到未开始；只改名字不影响正在进行的计时。
    pub fn edit_timer(&mut self, id: Id, name: Option<&str>, ms: Option<i64>) -> Res<()> {
        if let Some(ms) = ms {
            self.check_duration(ms)?;
        }
        let t = self.timer_mut(id)?;
        if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
            t.name = n.into();
        }
        if let Some(ms) = ms.filter(|m| *m != t.duration) {
            t.duration = ms;
            t.run = Run::Idle;
        }
        self.emit("timer.updated", json!({"id": id}), None);
        Ok(())
    }
    pub fn start_timer(&mut self, id: Id, now: i64) -> Res<()> {
        let t = self.timer_mut(id)?;
        let left = match t.run {
            Run::Running { .. } => return Ok(()),
            Run::Paused { left } => left,
            Run::Idle | Run::Done => t.duration,
        };
        t.run = Run::Running { end_at: now + left };
        self.emit("timer.started", json!({"id": id, "end_at": iso(now + left)}), None);
        Ok(())
    }
    pub fn pause_timer(&mut self, id: Id, now: i64) -> Res<()> {
        let t = self.timer_mut(id)?;
        if let Run::Running { end_at } = t.run {
            t.run = Run::Paused { left: (end_at - now).max(1) };
            self.emit("timer.paused", json!({"id": id}), None);
        }
        Ok(())
    }
    pub fn reset_timer(&mut self, id: Id) -> Res<()> {
        self.timer_mut(id)?.run = Run::Idle;
        self.emit("timer.reset", json!({"id": id}), None);
        Ok(())
    }
    pub fn delete_timer(&mut self, id: Id) -> Res<()> {
        self.timer_mut(id)?;
        self.d.timers.retain(|t| t.id != id);
        self.d.order.retain(|&i| i != id);
        self.emit("timer.deleted", json!({"id": id}), None);
        Ok(())
    }

    // ---------- 任务 ----------

    pub fn find_task(&self, source: &str, ext: &str) -> Option<&Task> {
        self.d.tasks.iter().find(|t| t.source == source && t.ext == ext)
    }
    /// 新建或更新。`ext` 为空表示新建一个本机任务。
    pub fn upsert_task(&mut self, src: Task, now: i64) -> Res<Id> {
        if src.title.trim().is_empty() {
            return Err("任务标题不能为空".into());
        }
        let i = self.d.tasks.iter().position(|t| !src.ext.is_empty() && t.source == src.source && t.ext == src.ext);
        let Some(i) = i else {
            let id = self.new_id();
            let ext = if src.ext.is_empty() { id.to_string() } else { src.ext.clone() };
            // 已经过期的任务照常显示“已超时”，但不补发提醒
            let notified = src.due.is_some_and(|d| d <= now);
            self.d.tasks.push(Task { id, ext, created: now, notified, ..src });
            self.d.order.push(id);
            self.emit("task.created", json!({"id": id}), None);
            return Ok(id);
        };
        let t = &mut self.d.tasks[i];
        let new = Task {
            id: t.id, created: t.created, focus_ms: t.focus_ms,
            notified: if t.due == src.due { t.notified } else { src.due.is_some_and(|d| d <= now) },
            ..src
        };
        let id = t.id;
        if *t != new {
            *t = new;
            self.emit("task.updated", json!({"id": id}), None);
        }
        Ok(id)
    }
    /// 用整份清单替换某个来源的任务：清单里没有的删除，其余新建或更新。
    pub fn sync_tasks(&mut self, source: &str, list: Vec<Task>, now: i64) -> Res<(usize, usize)> {
        if list.iter().any(|t| t.ext.is_empty() || t.title.trim().is_empty()) {
            return Err("每个任务都要有 id 和 title".into());
        }
        let gone: Vec<Id> = self.d.tasks.iter()
            .filter(|t| t.source == source && !list.iter().any(|n| n.ext == t.ext))
            .map(|t| t.id)
            .collect();
        for id in &gone {
            self.delete_task(*id)?;
        }
        let n = list.len();
        for t in list {
            self.upsert_task(Task { source: source.into(), ..t }, now)?;
        }
        Ok((n, gone.len()))
    }
    pub fn set_done(&mut self, id: Id, done: bool) -> Res<()> {
        let t = self.d.tasks.iter_mut().find(|t| t.id == id).ok_or(format!("没有编号为 {id} 的任务"))?;
        if t.done != done {
            t.done = done;
            let data = json!({"id": id, "source": t.source, "task_id": t.ext, "done": done});
            self.emit("task.done_changed", data, None);
        }
        Ok(())
    }
    pub fn delete_task(&mut self, id: Id) -> Res<()> {
        let t = self.task(id).ok_or(format!("没有编号为 {id} 的任务"))?;
        let data = json!({"id": id, "source": t.source, "task_id": t.ext});
        self.d.tasks.retain(|t| t.id != id);
        self.d.order.retain(|&i| i != id);
        if self.d.focus.task == Some(id) {
            self.d.focus.task = None;
        }
        if let Some(r) = &mut self.d.focus.run {
            if r.task == Some(id) {
                r.task = None;
            }
        }
        self.emit("task.deleted", data, None);
        Ok(())
    }

    // ---------- 闹钟 ----------

    pub fn next_ring(a: &Alarm, now: i64) -> i64 {
        let c = local(now, None);
        let today = days_from_civil(c.y, c.mo, c.d);
        (0..=8)
            .filter_map(|i| {
                let (y, mo, d) = civil_from_days(today + i);
                let at = Civil { y, mo, d, h: a.hour, mi: a.minute, s: 0 };
                let ms = to_utc(&at);
                ((a.days == 0 || a.days >> at.weekday() & 1 == 1) && ms > now).then_some(ms)
            })
            .next()
            .unwrap_or(now + DAY)
    }
    /// id 为 0 时新建。
    pub fn put_alarm(&mut self, mut a: Alarm, now: i64) -> Res<Id> {
        if a.hour > 23 || a.minute > 59 {
            return Err("闹钟时间不正确".into());
        }
        if a.name.trim().is_empty() {
            a.name = "闹钟".into();
        }
        a.days &= 0x7f;
        a.snooze = None;
        a.next = a.enabled.then(|| Self::next_ring(&a, now));
        let id = if a.id == 0 {
            a.id = self.new_id();
            self.d.alarms.push(a.clone());
            a.id
        } else {
            let id = a.id;
            *self.d.alarms.iter_mut().find(|x| x.id == id).ok_or(format!("没有编号为 {id} 的闹钟"))? = a;
            id
        };
        self.d.alarms.sort_by_key(|a| (a.hour, a.minute, a.id));
        self.emit("alarm.updated", json!({"id": id}), None);
        Ok(id)
    }
    pub fn alarm(&self, id: Id) -> Res<&Alarm> {
        self.d.alarms.iter().find(|a| a.id == id).ok_or(format!("没有编号为 {id} 的闹钟"))
    }
    pub fn enable_alarm(&mut self, id: Id, on: bool, now: i64) -> Res<()> {
        let a = Alarm { enabled: on, ..self.alarm(id)?.clone() };
        self.put_alarm(a, now).map(|_| ())
    }
    pub fn snooze_alarm(&mut self, id: Id, now: i64) -> Res<()> {
        let a = self.d.alarms.iter_mut().find(|a| a.id == id).ok_or("闹钟已删除")?;
        a.snooze = Some(now + a.snooze_min.max(1) as i64 * MIN);
        self.emit("alarm.snoozed", json!({"id": id}), None);
        Ok(())
    }
    pub fn delete_alarm(&mut self, id: Id) -> Res<()> {
        self.alarm(id)?;
        self.d.alarms.retain(|a| a.id != id);
        self.emit("alarm.deleted", json!({"id": id}), None);
        Ok(())
    }

    // ---------- 秒表 ----------

    pub fn sw_toggle(&mut self, now: i64) {
        let s = &mut self.d.stopwatch;
        match s.since.take() {
            Some(t) => s.acc += (now - t).max(0),
            None => s.since = Some(now),
        }
        let running = s.since.is_some();
        self.emit("stopwatch.changed", json!({"running": running}), None);
    }
    pub fn sw_lap(&mut self, now: i64) {
        if self.d.stopwatch.since.is_some() {
            let t = self.d.stopwatch.elapsed(now);
            self.d.stopwatch.laps.push(t);
            self.emit("stopwatch.lap", json!({"total_ms": t}), None);
        }
    }
    pub fn sw_reset(&mut self) {
        self.d.stopwatch = Stopwatch::default();
        self.emit("stopwatch.changed", json!({"running": false}), None);
    }

    // ---------- 专注时段 ----------

    /// 把总时长切成“专注 / 休息”交替的几段；结尾不足一次休息加专注的零头并入最后一段专注。
    pub fn focus_plan(&self, total_min: i64, skip_breaks: bool) -> Vec<(Phase, i64)> {
        let s = &self.d.settings;
        if skip_breaks {
            return vec![(Phase::Focus, total_min * MIN)];
        }
        let (mut left, mut plan, mut n) = (total_min, Vec::new(), 0);
        loop {
            n += 1;
            let (phase, brk) = if s.long_break_every > 0 && n % s.long_break_every == 0 {
                (Phase::LongBreak, s.long_break_min)
            } else {
                (Phase::Break, s.break_min)
            };
            // 休息之后至少还要剩下和休息一样长的专注，否则不再切
            if left < s.focus_min + brk * 2 {
                plan.push((Phase::Focus, left * MIN));
                return plan;
            }
            plan.push((Phase::Focus, s.focus_min * MIN));
            plan.push((phase, brk * MIN));
            left -= s.focus_min + brk;
        }
    }
    pub fn start_focus(&mut self, total_min: i64, skip: bool, task: Option<Id>, now: i64) -> Res<()> {
        if self.d.focus.run.is_some() {
            return Err("已有专注时段在进行，先结束它".into());
        }
        if !(1..=1440).contains(&total_min) {
            return Err("专注时长应在 1 到 1440 分钟之间".into());
        }
        if task.is_some_and(|t| self.task(t).is_none()) {
            return Err("没有这个任务".into());
        }
        let plan = self.focus_plan(total_min, skip);
        let run = Run::Running { end_at: now + plan[0].1 };
        self.d.focus = Focus {
            total_min, skip_breaks: skip, task,
            run: Some(FocusRun { plan, idx: 0, run, task, credited: 0 }),
        };
        self.emit("focus.started", json!({"minutes": total_min, "task": self.task_ref(task)}), None);
        Ok(())
    }
    fn task_ref(&self, id: Option<Id>) -> Value {
        id.and_then(|i| self.task(i)).map_or(Value::Null, |t| json!({"source": t.source, "id": t.ext, "title": t.title}))
    }
    /// 把当前专注段里新花掉的时间记到今天和所选任务上。
    fn credit(&mut self, now: i64) {
        let Some(r) = &mut self.d.focus.run else { return };
        let (phase, len) = r.seg();
        if phase != Phase::Focus {
            return;
        }
        let used = len - r.left(now);
        let add = used - r.credited;
        if add <= 0 {
            return;
        }
        r.credited = used;
        let task = r.task;
        *self.d.history.entry(local(now, None).date_key()).or_default() += add;
        if let Some(t) = self.d.tasks.iter_mut().find(|t| Some(t.id) == task) {
            t.focus_ms += add;
        }
        self.dirty = true;
    }
    pub fn focus_toggle(&mut self, now: i64) -> Res<()> {
        self.credit(now);
        let r = self.d.focus.run.as_mut().ok_or("当前没有专注时段")?;
        r.run = match r.run {
            Run::Paused { left } => Run::Running { end_at: now + left },
            _ => Run::Paused { left: r.left(now).max(1) },
        };
        let paused = matches!(r.run, Run::Paused { .. });
        self.emit("focus.changed", json!({"paused": paused}), None);
        Ok(())
    }
    pub fn stop_focus(&mut self, now: i64) -> Res<()> {
        self.credit(now);
        let r = self.d.focus.run.take().ok_or("当前没有专注时段")?;
        let task = self.task_ref(r.task);
        self.emit("focus.stopped", json!({"task": task}), None);
        Ok(())
    }
    /// 结束当前这一段，进入下一段；没有下一段就结束整个时段。
    pub fn next_phase(&mut self, at: i64, silent: bool) -> Res<()> {
        self.credit(at);
        let r = self.d.focus.run.as_mut().ok_or("当前没有专注时段")?;
        let was = r.seg().0;
        if r.idx + 1 >= r.plan.len() {
            let mins: i64 = r.plan.iter().filter(|p| p.0 == Phase::Focus).map(|p| p.1 / MIN).sum();
            let r = self.d.focus.run.take().unwrap();
            let task = self.task_ref(r.task);
            let ring = (!silent).then(|| Ring {
                kind: RingKind::Focus, title: "专注时段已完成".into(), body: format!("这次专注了 {mins} 分钟"),
                sound: self.d.settings.focus_sound.clone(), sticky: false, snooze_min: 0,
            });
            self.emit("focus.finished", json!({"focus_minutes": mins, "task": task}), ring);
            return Ok(());
        }
        r.idx += 1;
        r.credited = 0;
        let (phase, len) = r.seg();
        r.run = Run::Running { end_at: at + len };
        let s = &self.d.settings;
        let (title, sound) = match was {
            Phase::Focus => ("休息一下", &s.focus_sound),
            _ => ("继续专注", &s.break_sound),
        };
        let ring = (!silent).then(|| Ring {
            kind: RingKind::Focus, title: title.into(), body: format!("接下来 {} 分钟", len / MIN),
            sound: sound.clone(), sticky: false, snooze_min: 0,
        });
        self.emit("focus.phase", json!({"phase": phase, "minutes": len / MIN}), ring);
        Ok(())
    }
    /// 某天的专注毫秒数，含正在进行、尚未记入的部分。
    pub fn focus_on(&self, day: &str, now: i64) -> i64 {
        let live = match &self.d.focus.run {
            Some(r) if r.seg().0 == Phase::Focus && local(now, None).date_key() == day => {
                (r.seg().1 - r.left(now) - r.credited).max(0)
            }
            _ => 0,
        };
        self.d.history.get(day).copied().unwrap_or(0) + live
    }
    /// (今天, 昨天, 连续达标天数)
    pub fn progress(&self, now: i64) -> (i64, i64, i64) {
        let c = local(now, None);
        let today = days_from_civil(c.y, c.mo, c.d);
        let on = |back: i64| {
            let (y, mo, d) = civil_from_days(today - back);
            self.focus_on(&format!("{y:04}-{mo:02}-{d:02}"), now)
        };
        let goal = self.d.settings.goal_min.max(1) * MIN;
        let mut streak = (1..).take_while(|&i| on(i) >= goal).count() as i64;
        if on(0) >= goal {
            streak += 1;
        }
        (on(0), on(1), streak)
    }

    // ---------- 时间推进 ----------

    /// 处理所有到点的事。应在每次唤醒时调用。
    pub fn tick(&mut self, now: i64, tick: i64) {
        // 用户改了系统时间：正在走的计时不受影响，闹钟按新时间重排
        if let Some((w, t)) = self.clock {
            let shift = (now - w) - (tick - t);
            if shift.abs() > 2 * SEC {
                self.shift(shift, now);
            }
        }
        self.clock = Some((now, tick));

        for i in 0..self.d.timers.len() {
            let t = &mut self.d.timers[i];
            if let Run::Running { end_at } = t.run {
                if end_at <= now {
                    t.run = Run::Done;
                    let late = now - end_at > LATE;
                    let ring = Ring {
                        kind: RingKind::Timer(t.id),
                        title: t.name.clone(),
                        body: if late { format!("已在 {} 前结束", span(now - end_at)) } else { "时间到".into() },
                        sound: if late { String::new() } else { self.d.settings.timer_sound.clone() },
                        sticky: true,
                        snooze_min: 0,
                    };
                    let data = json!({"id": t.id, "name": t.name, "late": late});
                    self.emit("timer.finished", data, Some(ring));
                }
            }
        }
        for i in 0..self.d.tasks.len() {
            let t = &mut self.d.tasks[i];
            if !t.done && !t.notified && t.due.is_some_and(|d| d <= now) {
                t.notified = true;
                let late = now - t.due.unwrap() > LATE;
                let ring = Ring {
                    kind: RingKind::Task(t.id),
                    title: t.title.clone(),
                    body: if late { format!("已超过截止时间 {}", span(now - t.due.unwrap())) } else { "到截止时间了".into() },
                    sound: if late { String::new() } else { self.d.settings.timer_sound.clone() },
                    sticky: true,
                    snooze_min: 0,
                };
                let data = json!({"id": t.id, "source": t.source, "task_id": t.ext, "title": t.title});
                self.emit("task.due", data, Some(ring));
            }
        }
        for i in 0..self.d.alarms.len() {
            let a = &mut self.d.alarms[i];
            let mut hit = None;
            if a.snooze.is_some_and(|t| t <= now) {
                hit = a.snooze.take();
            }
            if a.enabled {
                match a.next {
                    None => a.next = Some(Self::next_ring(a, now)),
                    Some(t) if t <= now => {
                        hit = Some(t);
                        if a.days == 0 {
                            a.enabled = false;
                            a.next = None;
                        } else {
                            a.next = Some(Self::next_ring(a, now));
                        }
                    }
                    _ => {}
                }
            }
            if let Some(at) = hit {
                let late = now - at > LATE;
                let ring = Ring {
                    kind: RingKind::Alarm(a.id),
                    title: a.name.clone(),
                    body: format!("{}{:02}:{:02}", if late { "错过的闹钟 " } else { "" }, a.hour, a.minute),
                    sound: if late { String::new() } else { a.sound.clone() },
                    sticky: true,
                    snooze_min: if late { 0 } else { a.snooze_min },
                };
                let data = json!({"id": a.id, "name": a.name, "late": late});
                self.emit("alarm.rang", data, Some(ring));
            }
        }
        // 专注时段：错过太久（电脑睡着了）就在那一段结束处停止，不把睡眠算成专注
        while let Some(FocusRun { run: Run::Running { end_at }, .. }) = self.d.focus.run {
            if end_at > now {
                break;
            }
            if now - end_at > LATE {
                let _ = self.stop_focus(end_at);
            } else {
                let _ = self.next_phase(end_at, false);
            }
        }
    }

    fn shift(&mut self, by: i64, now: i64) {
        let mv = |r: &mut Run| {
            if let Run::Running { end_at } = r {
                *end_at += by
            }
        };
        self.d.timers.iter_mut().for_each(|t| mv(&mut t.run));
        if let Some(r) = &mut self.d.focus.run {
            mv(&mut r.run);
        }
        if let Some(s) = &mut self.d.stopwatch.since {
            *s += by;
        }
        self.reschedule_alarms(now);
    }
    /// 系统时间或时区变了之后重排闹钟。
    pub fn reschedule_alarms(&mut self, now: i64) {
        for a in &mut self.d.alarms {
            if a.enabled {
                a.next = Some(Self::next_ring(a, now));
            }
        }
        self.dirty = true;
    }

    /// 下一件必须准时处理的事的时刻；没有就返回 None，程序可以一直睡。
    pub fn next_due(&self) -> Option<i64> {
        let end = |r: &Run| if let Run::Running { end_at } = r { Some(*end_at) } else { None };
        self.d.timers.iter().filter_map(|t| end(&t.run))
            .chain(self.d.tasks.iter().filter(|t| !t.done && !t.notified).filter_map(|t| t.due))
            .chain(self.d.alarms.iter().flat_map(|a| [a.next.filter(|_| a.enabled), a.snooze]).flatten())
            .chain(self.d.focus.run.iter().filter_map(|r| end(&r.run)))
            .min()
    }
}
