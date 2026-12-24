//! 对外命令的唯一入口。命令行、MCP 和其他应用最终都调用 `call(方法, 参数)`。
//! 方法名为 `<领域>.<动作>`；参数与返回值都是 JSON。说明见 docs/API.md。
use super::model::*;
use super::store::{Res, Store};
use super::time::*;
use super::{cities, model};
use serde_json::{json, Map, Value};

/// 参数读取。字段名写错时直接报错，不静默忽略，调用方（尤其是 AI）才能自己改正。
struct Args<'a> {
    m: Option<&'a Map<String, Value>>,
}
impl<'a> Args<'a> {
    fn new(v: &'a Value, allowed: &[&str]) -> Res<Args<'a>> {
        let m = match v {
            Value::Null => None,
            Value::Object(m) => Some(m),
            _ => return Err("参数必须是 JSON 对象".into()),
        };
        if let Some(k) = m.and_then(|m| m.keys().find(|k| !allowed.contains(&k.as_str()))) {
            return Err(format!("不认识的参数 {k}；可用参数：{}", if allowed.is_empty() { "无".into() } else { allowed.join("、") }));
        }
        Ok(Args { m })
    }
    fn get(&self, k: &str) -> Option<&'a Value> {
        self.m?.get(k).filter(|v| !v.is_null())
    }
    fn str(&self, k: &str) -> Res<Option<&'a str>> {
        self.get(k).map(|v| v.as_str().ok_or(format!("{k} 应是文本"))).transpose()
    }
    fn int(&self, k: &str) -> Res<Option<i64>> {
        self.get(k).map(|v| v.as_i64().ok_or(format!("{k} 应是整数"))).transpose()
    }
    fn bool(&self, k: &str) -> Res<Option<bool>> {
        self.get(k).map(|v| v.as_bool().ok_or(format!("{k} 应是 true 或 false"))).transpose()
    }
    fn id(&self) -> Res<Id> {
        self.int("id")?.filter(|i| *i > 0).map(|i| i as Id).ok_or("缺少 id".into())
    }
    fn duration(&self, k: &str) -> Res<Option<i64>> {
        let bad = || format!("{k} 格式不对，可写 \"1h30m\"、\"25m\"、\"1:30:00\" 或秒数");
        self.get(k)
            .map(|v| match v {
                Value::Number(n) => n.as_i64().filter(|n| *n >= 0).and_then(|n| n.checked_mul(SEC)).ok_or_else(bad),
                Value::String(s) => parse_duration(s).ok_or_else(bad),
                _ => Err(bad()),
            })
            .transpose()
    }
}
fn when(v: &Value) -> Res<Option<i64>> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => parse_when(s).map(Some)
            .ok_or("due 格式不对，可写 \"2026-12-31\"、\"2026-12-31 18:00\" 或带时区的 RFC 3339 时间".into()),
        Value::Number(n) => n.as_i64().map(Some).ok_or("due 应是 UTC 毫秒".into()),
        _ => Err("due 应是文本或 UTC 毫秒".into()),
    }
}

fn run_name(r: &Run) -> &'static str {
    match r {
        Run::Idle => "idle",
        Run::Running { .. } => "running",
        Run::Paused { .. } => "paused",
        Run::Done => "finished",
    }
}
fn timer_json(t: &Timer, now: i64) -> Value {
    let end = if let Run::Running { end_at } = t.run { json!(iso(end_at)) } else { Value::Null };
    json!({"id": t.id, "type": "timer", "name": t.name, "state": run_name(&t.run),
        "duration_s": t.duration / SEC, "remaining_s": (t.left(now) + SEC - 1) / SEC,
        "remaining": hms(t.left(now)), "ends_at": end})
}
fn task_json(t: &Task, now: i64) -> Value {
    json!({"id": t.id, "type": "task", "source": t.source, "task_id": t.ext, "title": t.title, "done": t.done,
        "due": t.due.map(iso), "remaining_s": t.due.map(|d| (d - now).div_euclid(SEC)),
        "remaining_hours": t.due.map(|d| ((d - now) as f64 / HOUR as f64 * 10.0).round() / 10.0),
        "overdue": t.due.is_some_and(|d| d <= now) && !t.done,
        "focus_minutes": t.focus_ms / MIN, "url": t.url})
}
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
fn alarm_json(a: &Alarm) -> Value {
    let days: Vec<_> = (0..7).filter(|i| a.days >> i & 1 == 1).map(|i| DAYS[i]).collect();
    json!({"id": a.id, "name": a.name, "time": format!("{:02}:{:02}", a.hour, a.minute), "days": days,
        "enabled": a.enabled, "sound": a.sound, "snooze_minutes": a.snooze_min,
        "next": a.next.filter(|_| a.enabled).map(iso), "snoozed_until": a.snooze.map(iso)})
}
fn focus_json(st: &Store, now: i64) -> Value {
    let (today, yesterday, streak) = st.progress(now);
    let f = &st.d.focus;
    let run = f.run.as_ref().map(|r| {
        json!({"phase": r.seg().0, "state": run_name(&r.run), "remaining": hms(r.left(now)),
            "remaining_s": (r.left(now) + SEC - 1) / SEC, "segment": r.idx + 1, "segments": r.plan.len(),
            "task": r.task.and_then(|i| st.task(i)).map(|t| task_json(t, now))})
    });
    json!({"running": run, "today_minutes": today / MIN, "yesterday_minutes": yesterday / MIN,
        "streak_days": streak, "goal_minutes": st.d.settings.goal_min})
}
fn sw_json(st: &Store, now: i64) -> Value {
    let s = &st.d.stopwatch;
    json!({"running": s.since.is_some(), "elapsed_ms": s.elapsed(now), "laps_total_ms": s.laps})
}
fn world_json(st: &Store, now: i64) -> Value {
    let here = offset_min(now, None);
    st.d.cities.iter().filter_map(|k| cities::find(k)).map(|c| {
        let tz = find_tz(c.tz);
        let l = local(now, tz.as_ref());
        json!({"city": c.key, "name": c.name, "date": l.date_key(), "time": format!("{:02}:{:02}", l.h, l.mi),
            "offset_from_local_minutes": offset_min(now, tz.as_ref()) - here})
    }).collect()
}
fn countdowns_json(st: &Store, now: i64) -> Value {
    st.countdowns().into_iter()
        .map(|i| st.timer(i).map(|t| timer_json(t, now)).unwrap_or_else(|| task_json(st.task(i).unwrap(), now)))
        .collect()
}

fn read_task(v: &Value) -> Res<Task> {
    let a = Args::new(v, &["source", "id", "title", "due", "done", "url"])?;
    let ext = match a.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        None => String::new(),
        _ => return Err("id 应是文本".into()),
    };
    Ok(Task {
        source: a.str("source")?.unwrap_or(LOCAL).into(),
        ext,
        title: a.str("title")?.unwrap_or("").trim().into(),
        due: a.get("due").map_or(Ok(None), when)?,
        done: a.bool("done")?.unwrap_or(false),
        url: a.str("url")?.unwrap_or("").into(),
        ..Default::default()
    })
}
fn read_alarm(a: &Args, mut x: Alarm) -> Res<Alarm> {
    if let Some(t) = a.str("time")? {
        let p: Vec<u32> = t.split(':').filter_map(|v| v.parse().ok()).collect();
        let [h, m] = p[..] else { return Err("time 应写成 \"07:30\"".into()) };
        (x.hour, x.minute) = (h, m);
    }
    if let Some(n) = a.str("name")? {
        x.name = n.into();
    }
    if let Some(v) = a.get("days") {
        let list = v.as_array().ok_or("days 应是数组，如 [\"mon\",\"tue\"]")?;
        x.days = 0;
        for d in list {
            let i = d.as_str().and_then(|s| DAYS.iter().position(|n| *n == s))
                .ok_or(format!("days 只能用 {}", DAYS.join("、")))?;
            x.days |= 1 << i;
        }
    }
    if let Some(s) = a.str("sound")? {
        x.sound = check_sound(s)?;
    }
    if let Some(n) = a.int("snooze_minutes")? {
        x.snooze_min = n.clamp(0, 60) as u32;
    }
    if let Some(e) = a.bool("enabled")? {
        x.enabled = e;
    }
    Ok(x)
}
fn check_sound(s: &str) -> Res<String> {
    if SOUNDS.iter().any(|x| x.0 == s) {
        Ok(s.into())
    } else {
        Err(format!("没有铃声 {s}；可用 Alarm01–Alarm10、Ring01–Ring10，空文本为静音"))
    }
}

/// 改设置。界面和接口共用，范围检查只写在这里。
pub fn set_setting(s: &mut Settings, key: &str, v: &Value) -> Res<()> {
    let int = |lo: i64, hi: i64| {
        v.as_i64().filter(|n| (lo..=hi).contains(n)).ok_or(format!("{key} 应是 {lo} 到 {hi} 之间的整数"))
    };
    let text = || v.as_str().ok_or(format!("{key} 应是文本"));
    let flag = || v.as_bool().ok_or(format!("{key} 应是 true 或 false"));
    let one_of = |list: &[&str]| {
        text()?.to_string().pipe(|t| if list.contains(&t.as_str()) { Ok(t) } else { Err(format!("{key} 只能是 {}", list.join("、"))) })
    };
    match key {
        "theme" => s.theme = one_of(&["system", "light", "dark"])?,
        "max_hours" => s.max_hours = int(1, model::MAX_HOURS_CAP)?,
        "countdown_view" => s.countdown_view = one_of(&["list", "grid"])?,
        "close_to_tray" => s.close_to_tray = flag()?,
        "focus_min" => s.focus_min = int(1, 240)?,
        "break_min" => s.break_min = int(1, 60)?,
        "long_break_min" => s.long_break_min = int(1, 120)?,
        "long_break_every" => s.long_break_every = int(0, 12)?,
        "goal_min" => s.goal_min = int(5, 1440)?,
        "timer_sound" => s.timer_sound = check_sound(text()?)?,
        "focus_sound" => s.focus_sound = check_sound(text()?)?,
        "break_sound" => s.break_sound = check_sound(text()?)?,
        _ => return Err(format!("没有可修改的设置项 {key}")),
    }
    Ok(())
}
trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl Pipe for String {}

/// 执行一条命令。
pub fn call(st: &mut Store, method: &str, p: &Value, now: i64) -> Res<Value> {
    let args = |allowed: &[&str]| Args::new(p, allowed);
    let timer = |st: &Store, id: Id| timer_json(st.timer(id).unwrap(), now);
    let task = |st: &Store, id: Id| task_json(st.task(id).unwrap(), now);
    Ok(match method {
        "status.get" => {
            args(&[])?;
            json!({"now": iso(now), "countdowns": countdowns_json(st, now), "focus": focus_json(st, now),
                "alarms": st.d.alarms.iter().map(alarm_json).collect::<Vec<_>>(),
                "stopwatch": sw_json(st, now), "world": world_json(st, now)})
        }

        "countdown.list" => { args(&[])?; countdowns_json(st, now) }
        "countdown.move" => {
            let a = args(&["id", "index"])?;
            let i = a.int("index")?.filter(|i| *i >= 0).ok_or("缺少 index（从 0 开始）")?;
            st.move_countdown(a.id()?, i as usize)?;
            countdowns_json(st, now)
        }

        "timer.list" => { args(&[])?; st.d.timers.iter().map(|t| timer_json(t, now)).collect() }
        "timer.create" => {
            let a = args(&["duration", "name", "start"])?;
            let ms = a.duration("duration")?.ok_or("缺少 duration")?;
            let id = st.add_timer(a.str("name")?.unwrap_or(""), ms)?;
            if a.bool("start")?.unwrap_or(false) {
                st.start_timer(id, now)?;
            }
            timer(st, id)
        }
        "timer.update" => {
            let a = args(&["id", "name", "duration"])?;
            st.edit_timer(a.id()?, a.str("name")?, a.duration("duration")?)?;
            timer(st, a.id()?)
        }
        "timer.start" => { let i = args(&["id"])?.id()?; st.start_timer(i, now)?; timer(st, i) }
        "timer.pause" => { let i = args(&["id"])?.id()?; st.pause_timer(i, now)?; timer(st, i) }
        "timer.reset" => { let i = args(&["id"])?.id()?; st.reset_timer(i)?; timer(st, i) }
        "timer.delete" => { let i = args(&["id"])?.id()?; st.delete_timer(i)?; json!({"deleted": i}) }

        "task.list" => {
            let a = args(&["source"])?;
            let src = a.str("source")?;
            st.d.tasks.iter().filter(|t| src.is_none_or(|s| t.source == s)).map(|t| task_json(t, now)).collect()
        }
        "task.upsert" => { let i = st.upsert_task(read_task(p)?, now)?; task(st, i) }
        "task.sync" => {
            let a = args(&["source", "tasks"])?;
            let src = a.str("source")?.filter(|s| !s.is_empty() && *s != LOCAL).ok_or("缺少 source（来源应用名，不能是 local）")?;
            let list = a.get("tasks").and_then(Value::as_array).ok_or("tasks 应是数组")?;
            let list = list.iter().map(read_task).collect::<Res<Vec<_>>>()?;
            let (kept, removed) = st.sync_tasks(src, list, now)?;
            json!({"kept": kept, "removed": removed})
        }
        "task.done" | "task.delete" => {
            let a = args(&["source", "id", "done"])?;
            let ext = a.get("id").map(|v| v.as_str().map_or(v.to_string(), String::from)).ok_or("缺少 id")?;
            let src = a.str("source")?.unwrap_or(LOCAL);
            let id = st.find_task(src, &ext).ok_or(format!("来源 {src} 里没有任务 {ext}"))?.id;
            if method == "task.delete" {
                st.delete_task(id)?;
                json!({"deleted": ext})
            } else {
                st.set_done(id, a.bool("done")?.unwrap_or(true))?;
                task(st, id)
            }
        }

        "alarm.list" => { args(&[])?; st.d.alarms.iter().map(alarm_json).collect() }
        "alarm.create" => {
            let a = args(&["time", "name", "days", "sound", "snooze_minutes", "enabled"])?;
            a.str("time")?.ok_or("缺少 time")?;
            let id = st.put_alarm(read_alarm(&a, Alarm::default())?, now)?;
            alarm_json(st.alarm(id)?)
        }
        "alarm.update" => {
            let a = args(&["id", "time", "name", "days", "sound", "snooze_minutes", "enabled"])?;
            let id = a.id()?;
            let x = read_alarm(&a, st.alarm(id)?.clone())?;
            st.put_alarm(x, now)?;
            alarm_json(st.alarm(id)?)
        }
        "alarm.delete" => { let i = args(&["id"])?.id()?; st.delete_alarm(i)?; json!({"deleted": i}) }

        "stopwatch.get" => { args(&[])?; sw_json(st, now) }
        "stopwatch.start" | "stopwatch.pause" => {
            args(&[])?;
            if st.d.stopwatch.since.is_some() != (method == "stopwatch.start") {
                st.sw_toggle(now);
            }
            sw_json(st, now)
        }
        "stopwatch.lap" => {
            args(&[])?;
            if st.d.stopwatch.since.is_none() {
                return Err("秒表没有在走".into());
            }
            st.sw_lap(now);
            sw_json(st, now)
        }
        "stopwatch.reset" => { args(&[])?; st.sw_reset(); sw_json(st, now) }

        "focus.get" => { args(&[])?; focus_json(st, now) }
        "focus.start" => {
            let a = args(&["minutes", "skip_breaks", "task_source", "task_id"])?;
            let task = match a.str("task_id")? {
                None => None,
                Some(t) => {
                    let s = a.str("task_source")?.unwrap_or(LOCAL);
                    Some(st.find_task(s, t).ok_or(format!("来源 {s} 里没有任务 {t}"))?.id)
                }
            };
            let mins = a.int("minutes")?.unwrap_or(st.d.focus.total_min);
            st.start_focus(mins, a.bool("skip_breaks")?.unwrap_or(st.d.focus.skip_breaks), task, now)?;
            focus_json(st, now)
        }
        "focus.pause" | "focus.resume" => {
            args(&[])?;
            let r = st.d.focus.run.as_ref().ok_or("当前没有专注时段")?;
            if matches!(r.run, Run::Paused { .. }) == (method == "focus.resume") {
                st.focus_toggle(now)?;
            }
            focus_json(st, now)
        }
        "focus.skip" => { args(&[])?; st.next_phase(now, true)?; focus_json(st, now) }
        "focus.stop" => { args(&[])?; st.stop_focus(now)?; focus_json(st, now) }

        "world.list" => { args(&[])?; world_json(st, now) }
        "world.search" => {
            let a = args(&["query"])?;
            cities::search(a.str("query")?.unwrap_or("")).iter()
                .map(|c| json!({"city": c.key, "name": c.name, "country": c.country})).collect()
        }
        "world.add" | "world.remove" => {
            let a = args(&["city"])?;
            let q = a.str("city")?.ok_or("缺少 city")?;
            let c = cities::find(q).ok_or(format!("没有城市 {q}，可先用 world.search 查找"))?;
            let had = st.d.cities.iter().any(|k| k == c.key);
            if method == "world.add" && !had {
                st.d.cities.push(c.key.into());
            } else if method == "world.remove" {
                st.d.cities.retain(|k| k != c.key);
            }
            st.dirty = true;
            world_json(st, now)
        }

        "settings.get" => { args(&[])?; serde_json::to_value(&st.d.settings).unwrap() }
        "settings.set" => {
            let m = p.as_object().filter(|m| !m.is_empty()).ok_or("至少给出一个设置项")?;
            let mut s = st.d.settings.clone();
            for (k, v) in m {
                set_setting(&mut s, k, v)?;
            }
            st.d.settings = s;
            st.dirty = true;
            serde_json::to_value(&st.d.settings).unwrap()
        }
        _ => return Err(format!("没有命令 {method}")),
    })
}
