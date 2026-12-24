//! `cola`：ClockCola 的命令行，同时是给 AI 用的 MCP 服务（`cola mcp`）。
//! 自己不存数据、不计时，只把命令转给界面程序；界面程序没开时先在托盘里启动它。
use clockcola::ipc::{self, Conn};
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

const HELP: &str = "\
cola —— ClockCola 命令行

用法
  cola status                         总览（加 --json 输出原始数据）
  cola <领域> <动作> [位置参数] [--参数 值]
  cola call <方法> ['<JSON 参数>']      直接调用接口；参数写 - 时从标准输入读取
  cola watch                          持续输出事件，每行一条 JSON
  cola mcp                            作为 MCP 服务运行（由 AI 工具启动）

常用
  cola timer create 25m --name 泡茶 --start
  cola timer start 3 | pause 3 | reset 3 | delete 3
  cola countdown list
  cola countdown move 3 --index 0
  cola task upsert --title 交报告 --due \"2026-12-31 18:00\"
  cola task done 12
  cola alarm create 07:30 --name 起床 --days mon,tue,wed,thu,fri
  cola focus start --minutes 60 | pause | resume | skip | stop
  cola stopwatch start | lap | pause | reset
  cola world add Tokyo
  cola settings set --max_hours 500
  cola app show --page countdown

时长可写 1h30m、25m、90s、1:30:00；日期可写 2026-12-31、\"2026-12-31 18:00\" 或 RFC 3339。
全部命令和参数见 docs/API.md。成功返回 0，失败返回 1 并把原因写到标准错误。";

struct Client {
    c: Option<Conn>,
}
impl Client {
    fn open(&mut self) -> Result<(), String> {
        if self.c.is_none() {
            self.c = Some(match ipc::connect() {
                Ok(c) => c,
                Err(_) => launch()?,
            });
        }
        Ok(())
    }
    fn call(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        for _ in 0..40 {
            match self.once(method, params)? {
                Some(v) => return Ok(v),
                // 旧的正在退出，命令没有执行：等它消失后重新连接（会自动拉起新的）
                None => {
                    self.c = None;
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        Err("ClockCola 一直在退出中，请稍后再试".into())
    }
    fn ask(&mut self, method: &str, params: &Value) -> Result<Option<String>, String> {
        let req = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let c = self.c.as_mut().unwrap();
        c.write_line(&req).map_err(|e| e.to_string())?;
        c.read_line().map_err(|e| e.to_string())
    }
    /// 发一条命令。返回 None 表示命令肯定没有执行（时钟正在退出或刚退出），可以重来。
    fn once(&mut self, method: &str, params: &Value) -> Result<Option<Value>, String> {
        // 新连接、或时钟可能已经重启过的旧连接，先用无副作用的命令探一下；探不通就重连
        self.open()?;
        if !matches!(self.ask("app.info", &Value::Null), Ok(Some(_))) {
            return Ok(None);
        }
        let Ok(Some(line)) = self.ask(method, params) else {
            // 探测刚通过又断了。只读的命令可以放心重来，其余的不知道执行了没有，如实报告
            if method.ends_with(".get") || method.ends_with(".list") {
                return Ok(None);
            }
            self.c = None;
            return Err("ClockCola 中断了连接，不确定这条命令是否已执行，请先查看状态".into());
        };
        let mut v: Value = serde_json::from_str(&line).map_err(|e| format!("回复无法解析：{e}"))?;
        match v.get("error") {
            Some(e) if e["code"] == ipc::EXITING => Ok(None),
            Some(e) => Err(e["message"].as_str().unwrap_or("未知错误").into()),
            None => Ok(Some(v["result"].take())),
        }
    }
}
fn launch() -> Result<Conn, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("ClockCola.exe");
    ipc::spawn_detached(&exe, "--background").map_err(|e| format!("无法启动 {}：{e}", exe.display()))?;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(c) = ipc::connect() {
            return Ok(c);
        }
    }
    Err("已启动 ClockCola，但 10 秒内没有连上".into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match run(&args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    };
    std::process::exit(code);
}
/// 输出一行；对方提前关闭管道（如 `| head`）时安静退出。
fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    if writeln!(o, "{s}").and_then(|_| o.flush()).is_err() {
        std::process::exit(0);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let mut cl = Client { c: None };
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a[..] {
        [] | ["help" | "--help" | "-h", ..] => out(HELP),
        ["--version" | "-V"] => out(concat!("cola ", env!("CARGO_PKG_VERSION"))),
        ["mcp"] => mcp(),
        ["watch"] => {
            cl.call("events.subscribe", &Value::Null)?;
            let c = cl.c.as_mut().unwrap();
            while let Ok(Some(l)) = c.read_line() {
                let v: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
                if v["method"] == "event" {
                    out(&v["params"].to_string());
                }
            }
            return Err("与 ClockCola 的连接已断开".into());
        }
        ["call", method, ref rest @ ..] => {
            let text = match rest {
                [] => "null".into(),
                ["-"] => std::io::read_to_string(std::io::stdin()).map_err(|e| e.to_string())?,
                [j] => j.to_string(),
                _ => return Err("call 只接受一个 JSON 参数".into()),
            };
            let p = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("参数不是有效的 JSON：{e}"))?;
            out(&serde_json::to_string_pretty(&cl.call(method, &p)?).unwrap());
        }
        ["status"] => status(&cl.call("status.get", &Value::Null)?),
        ["status", "--json"] => out(&serde_json::to_string_pretty(&cl.call("status.get", &Value::Null)?).unwrap()),
        [domain, action, ref rest @ ..] => {
            let p = flags(domain, action, rest)?;
            out(&serde_json::to_string_pretty(&cl.call(&format!("{domain}.{action}"), &p)?).unwrap());
        }
        [x] => return Err(format!("不认识 {x}，运行 cola help 查看用法")),
    }
    Ok(())
}

/// 位置参数对应的字段名
fn positional(domain: &str, action: &str) -> &'static [&'static str] {
    match (domain, action) {
        ("timer", "create") => &["duration", "name"],
        ("alarm", "create") => &["time", "name"],
        ("countdown", "move") => &["id", "index"],
        ("task", "upsert") => &["title"],
        ("world", "search") => &["query"],
        ("world", _) => &["city"],
        ("app", "show") => &["page"],
        ("focus", "start") => &["minutes"],
        ("timer" | "alarm" | "task", _) => &["id"],
        _ => &[],
    }
}
/// 命令行文字 → JSON 参数。只有这些字段按数字或真假处理，其余一律保留原文，
/// 免得名字叫 “123” 或 “true” 的计时器被误转。
fn flags(domain: &str, action: &str, rest: &[&str]) -> Result<Value, String> {
    let conv = |k: &str, v: &str| -> Result<Value, String> {
        Ok(match k {
            "id" if domain == "task" => json!(v),
            "id" | "index" | "minutes" | "snooze_minutes" | "max_hours" | "focus_min" | "break_min" | "long_break_min" | "long_break_every" | "goal_min" => {
                json!(v.parse::<i64>().map_err(|_| format!("{k} 应是整数"))?)
            }
            "start" | "enabled" | "done" | "skip_breaks" | "close_to_tray" => match v {
                "true" | "on" | "yes" => json!(true),
                "false" | "off" | "no" => json!(false),
                _ => return Err(format!("{k} 应是 true 或 false")),
            },
            "days" => v.split(',').filter(|d| !d.is_empty()).map(|d| json!(d)).collect(),
            _ => json!(v),
        })
    };
    let (names, mut n, mut m, mut i) = (positional(domain, action), 0, Map::new(), 0);
    while i < rest.len() {
        if let Some(k) = rest[i].strip_prefix("--") {
            let (k, v) = match k.split_once('=') {
                Some((k, v)) => (k, v),
                None if rest.get(i + 1).is_some_and(|v| !v.starts_with("--")) => {
                    i += 1;
                    (k, rest[i])
                }
                None => (k, "true"),
            };
            m.insert(k.into(), conv(k, v)?);
        } else {
            let k = names.get(n).ok_or(format!("多余的参数 {}", rest[i]))?;
            m.insert(k.to_string(), conv(k, rest[i])?);
            n += 1;
        }
        i += 1;
    }
    Ok(Value::Object(m))
}

fn status(v: &Value) {
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    out(&format!("现在 {}", s(&v["now"])));
    out("\n倒计时");
    for c in v["countdowns"].as_array().into_iter().flatten() {
        if c["type"] == "timer" {
            let st = match c["state"].as_str() { Some("running") => "进行中", Some("paused") => "已暂停", Some("finished") => "已结束", _ => "未开始" };
            out(&format!("  [{}] {}  {}  {st}", c["id"], c["remaining"].as_str().unwrap_or(""), s(&c["name"])));
        } else {
            let left = if c["overdue"] == true { "已超时".into() } else { format!("还剩 {} 小时", c["remaining_hours"]) };
            out(&format!("  [{}] {left}  {}  截止 {}", c["id"], s(&c["title"]), s(&c["due"])));
        }
    }
    let f = &v["focus"];
    out(&format!("\n专注  今天 {} / {} 分钟，连续达标 {} 天", f["today_minutes"], f["goal_minutes"], f["streak_days"]));
    if f["running"].is_object() {
        out(&format!("  {} 剩余 {}（第 {} / {} 段）", s(&f["running"]["phase"]), s(&f["running"]["remaining"]), f["running"]["segment"], f["running"]["segments"]));
    }
    out("\n闹钟");
    for a in v["alarms"].as_array().into_iter().flatten() {
        out(&format!("  [{}] {}  {}  {}", a["id"], s(&a["time"]), s(&a["name"]), if a["enabled"] == true { "开" } else { "关" }));
    }
}

// ---------- MCP ----------

const NEW_ERA: &str = "2026-07-28";
const OLD_ERA: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const INSTRUCTIONS: &str = "ClockCola 是用户电脑上的时钟：倒计时、任务截止时间、闹钟、秒表、专注时段（番茄钟）、世界时钟。\
先用 clock_status 看现状和各项编号，再操作。时长写 \"1h30m\"；日期时间不带时区时按用户本机时区。\
删除前先确认用户确实要删。";

/// 工具按领域合并，每个领域一个，用 action 区分动作：工具少，占用 AI 的上下文就少。
fn tools() -> Value {
    let tool = |name: &str, title: &str, desc: &str, actions: &[&str], props: Value, read: bool| {
        let mut p = json!({"action": {"type": "string", "enum": actions}});
        p.as_object_mut().unwrap().extend(props.as_object().unwrap().clone());
        json!({"name": name, "title": title, "description": desc,
            "inputSchema": {"type": "object", "properties": p, "required": ["action"], "additionalProperties": false},
            "annotations": {"readOnlyHint": read, "destructiveHint": actions.contains(&"delete"), "openWorldHint": false}})
    };
    let id = json!({"type": "integer", "description": "编号，见 clock_status"});
    json!([
        {"name": "clock_status", "title": "时钟总览",
            "description": "返回当前时间、全部倒计时与任务截止时间（含剩余小时数）、专注进度、闹钟、秒表和世界时钟。",
            "inputSchema": {"type": "object", "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}},
        tool("clock_timer", "计时器", "管理倒计时计时器。create 需要 duration；其余动作需要 id。start=true 表示建好就开始。",
            &["create", "update", "start", "pause", "reset", "delete"],
            json!({"id": id, "duration": {"type": "string", "description": "如 25m、1h30m、1:30:00；默认上限 200 小时"},
                "name": {"type": "string"}, "start": {"type": "boolean"}}), false),
        tool("clock_task", "任务与截止时间", "管理任务。带 due 的未完成任务会显示在倒计时列表里。\
            upsert：不给 id 是新建，给 id 是整条覆盖更新，要保留的字段（title、due）都要带上。done / delete 需要 id。\
            这里的 id 是任务的 task_id 文本，不是列表编号；其他应用的任务还要带 source。",
            &["list", "upsert", "done", "delete"],
            json!({"id": {"type": "string"}, "source": {"type": "string"}, "title": {"type": "string"},
                "due": {"type": "string", "description": "如 2026-12-31 18:00；只写日期表示当天结束"}, "done": {"type": "boolean"}, "url": {"type": "string"}}), false),
        tool("clock_order", "倒计时排序", "把一项（计时器或任务，id 为列表编号）移到倒计时列表的第 index 位，从 0 开始。",
            &["move"], json!({"id": id, "index": {"type": "integer", "minimum": 0}}), false),
        tool("clock_alarm", "闹钟", "管理闹钟。create 需要 time；update / delete 需要 id。不给 days 表示只响一次。",
            &["create", "update", "delete"],
            json!({"id": id, "time": {"type": "string", "description": "24 小时制，如 07:30"}, "name": {"type": "string"},
                "days": {"type": "array", "items": {"type": "string", "enum": ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]}},
                "snooze_minutes": {"type": "integer", "minimum": 0, "maximum": 60}, "enabled": {"type": "boolean"}}), false),
        tool("clock_focus", "专注时段", "控制专注时段（番茄钟）。minutes 是总时长，会自动穿插休息。skip 跳到下一段。",
            &["start", "pause", "resume", "skip", "stop"],
            json!({"minutes": {"type": "integer", "minimum": 1, "maximum": 1440}, "skip_breaks": {"type": "boolean"},
                "task_id": {"type": "string", "description": "把专注时间记到这个任务上"}, "task_source": {"type": "string"}}), false),
        tool("clock_stopwatch", "秒表", "控制秒表。", &["start", "pause", "lap", "reset"], json!({}), false),
        tool("clock_world", "世界时钟", "增删世界时钟城市。search 按中文名、国家或英文名查可用城市。", &["search", "add", "remove"],
            json!({"city": {"type": "string", "description": "add / remove 用，如 Tokyo 或 东京"}, "query": {"type": "string", "description": "search 用"}}), false),
        tool("clock_ring", "正在响的提醒", "查看或关闭当前弹出的到点提醒。", &["list", "dismiss"], json!({}), false)
    ])
}
/// 工具名 → 接口方法名的前缀
fn domain(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "clock_timer" => "timer",
        "clock_task" => "task",
        "clock_order" => "countdown",
        "clock_alarm" => "alarm",
        "clock_focus" => "focus",
        "clock_stopwatch" => "stopwatch",
        "clock_world" => "world",
        "clock_ring" => "ring",
        _ => return None,
    })
}

type RpcErr = (i64, String, Value);

/// 同时支持新版（2026-07-28，无握手，每个请求自带版本）和旧版（initialize 握手）的 MCP 客户端。
fn mcp() {
    let mut cl = Client { c: None };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                out(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}}).to_string());
                continue;
            }
        };
        // 没有 id 的是通知，不需要回复
        let Some(id) = v.get("id").filter(|i| !i.is_null()) else { continue };
        let r = match handle(&mut cl, v["method"].as_str().unwrap_or(""), &v["params"]) {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message, data)) => {
                let mut e = json!({"code": code, "message": message});
                if !data.is_null() {
                    e["data"] = data;
                }
                json!({"jsonrpc": "2.0", "id": id, "error": e})
            }
        };
        out(&r.to_string());
    }
}
fn handle(cl: &mut Client, method: &str, p: &Value) -> Result<Value, RpcErr> {
    let me = json!({"name": "clockcola", "title": "ClockCola", "version": env!("CARGO_PKG_VERSION")});
    let asked = p["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    let modern = asked.is_some() || method == "server/discover";
    if let Some(v) = asked.filter(|v| *v != NEW_ERA) {
        return Err((-32022, "Unsupported protocol version".into(), json!({"supported": [NEW_ERA], "requested": v})));
    }
    let mut r = match method {
        "initialize" => {
            let want = p["protocolVersion"].as_str().unwrap_or("");
            let ver = OLD_ERA.iter().find(|v| **v == want).unwrap_or(&OLD_ERA[0]);
            return Ok(json!({"protocolVersion": ver, "capabilities": {"tools": {}}, "serverInfo": me, "instructions": INSTRUCTIONS}));
        }
        "ping" => return Ok(json!({})),
        "server/discover" => json!({"supportedVersions": [NEW_ERA], "capabilities": {"tools": {}}, "instructions": INSTRUCTIONS}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => call_tool(cl, p)?,
        _ => return Err((-32601, format!("Method not found: {method}"), Value::Null)),
    };
    if modern {
        r["resultType"] = json!("complete");
        r["_meta"] = json!({"io.modelcontextprotocol/serverInfo": me});
        if method != "tools/call" {
            r["ttlMs"] = json!(3_600_000);
            r["cacheScope"] = json!("public");
        }
    }
    Ok(r)
}
fn call_tool(cl: &mut Client, p: &Value) -> Result<Value, RpcErr> {
    let name = p["name"].as_str().unwrap_or("");
    let mut args = p.get("arguments").cloned().filter(|v| !v.is_null()).unwrap_or(json!({}));
    let res = if name == "clock_status" {
        cl.call("status.get", &Value::Null)
    } else {
        let Some(d) = domain(name) else {
            return Err((-32602, format!("Unknown tool: {name}"), Value::Null));
        };
        let action = args.as_object_mut().and_then(|m| m.remove("action")).and_then(|a| a.as_str().map(String::from));
        // 动作必须在公开的清单里，不能借工具调用清单之外的接口（如 task.sync）
        let all = tools();
        let allowed = all.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["inputSchema"]["properties"]["action"]["enum"].clone();
        match action {
            Some(a) if allowed.as_array().unwrap().contains(&json!(a)) => cl.call(&format!("{d}.{a}"), &args),
            _ => Err(format!("action 应是 {allowed} 之一")),
        }
    };
    Ok(match res {
        Ok(v) => {
            // 旧版协议要求 structuredContent 是对象，数组包一层
            let v = if v.is_object() { v } else { json!({"items": v}) };
            json!({"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v, "isError": false})
        }
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    })
}
