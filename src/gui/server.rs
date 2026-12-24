//! 管道服务端。连接线程只收发文字，命令统一排队交给界面线程执行，数据始终只有一个线程在改。
use clockcola::ipc::{self, Conn};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, RecvTimeoutError, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_IPC: u32 = WM_APP + 2;
pub const WM_EXIT: u32 = WM_APP + 4;
pub static MAIN: AtomicIsize = AtomicIsize::new(0);
/// 已经决定退出：不再接受新命令
pub static CLOSING: AtomicBool = AtomicBool::new(false);
static QUEUE: Mutex<Vec<Req>> = Mutex::new(Vec::new());
static SUBS: Mutex<Vec<SyncSender<Arc<str>>>> = Mutex::new(Vec::new());

pub struct Req {
    pub method: String,
    pub params: Value,
    pub reply: Sender<Result<Value, String>>,
}
pub fn take() -> Vec<Req> {
    std::mem::take(&mut QUEUE.lock().unwrap())
}
/// 广播一条事件。订阅者处理不过来（积压 64 条）就断开它，不拖慢界面。
pub fn broadcast(kind: &str, data: &Value, at: &str) {
    let mut subs = SUBS.lock().unwrap();
    if subs.is_empty() {
        return;
    }
    let line: Arc<str> = json!({"jsonrpc": "2.0", "method": "event", "params": {"type": kind, "at": at, "data": data}}).to_string().into();
    subs.retain(|s| !matches!(s.try_send(line.clone()), Err(TrySendError::Full(_) | TrySendError::Disconnected(_))));
}

pub fn start() -> std::io::Result<()> {
    std::thread::Builder::new().stack_size(128 << 10).spawn(|| {
        if let Err(e) = ipc::serve(client) {
            let _ = ask("app.pipe_failed", json!(e.to_string()));
        }
    })?;
    Ok(())
}
fn ask(method: &str, params: Value) -> Result<Value, String> {
    let (tx, rx) = channel();
    QUEUE.lock().unwrap().push(Req { method: method.into(), params, reply: tx });
    unsafe { PostMessageW(MAIN.load(Ordering::Acquire) as _, WM_IPC, 0, 0) };
    rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| Err("时钟没有响应".into()))
}
fn client(mut c: Conn) {
    let mut quit = false;
    while let Ok(Some(line)) = c.read_line() {
        if line.is_empty() {
            continue;
        }
        let (id, res) = match serde_json::from_str::<Value>(&line) {
            Err(e) => (Value::Null, Err((-32700, format!("不是有效的 JSON：{e}")))),
            Ok(v) => {
                let id = v.get("id").cloned().unwrap_or(Value::Null);
                match v.get("method").and_then(Value::as_str) {
                    None => (id, Err((-32600, "缺少 method".into()))),
                    Some("app.pipe_failed") => (id, Err((-32601, "没有命令 app.pipe_failed".into()))),
                    Some(_) if CLOSING.load(Ordering::Acquire) => (id, Err((ipc::EXITING, "ClockCola 正在退出".into()))),
                    Some(m) => {
                        let r = ask(m, v.get("params").cloned().unwrap_or(Value::Null));
                        if m == "events.subscribe" && r.is_ok() {
                            return feed(c, id);
                        }
                        quit = m == "app.quit" && r.is_ok();
                        if quit {
                            CLOSING.store(true, Ordering::Release);
                        }
                        (id, r.map_err(|e| (-32000, e)))
                    }
                }
            }
        };
        let out = match res {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, msg)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}}),
        };
        let sent = c.write_line(&out.to_string());
        if quit {
            c.finish();
            unsafe { PostMessageW(MAIN.load(Ordering::Acquire) as _, WM_EXIT, 0, 0) };
            return;
        }
        if sent.is_err() {
            return;
        }
    }
    c.finish();
}
/// 订阅后这条连接只用来推送事件。每 30 秒发一次 ping，用来发现对方已经离开。
fn feed(mut c: Conn, id: Value) {
    let (tx, rx) = sync_channel(64);
    SUBS.lock().unwrap().push(tx);
    let mut line: Arc<str> = json!({"jsonrpc": "2.0", "id": id, "result": {"subscribed": true}}).to_string().into();
    while c.write_line(&line).is_ok() {
        line = match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => r#"{"jsonrpc":"2.0","method":"ping"}"#.into(),
            Err(_) => return,
        };
    }
}
