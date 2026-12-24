//! 本机命名管道：每行一条 JSON-RPC 2.0 消息。只允许当前用户访问，拒绝远程连接。
use std::ffi::c_void;
use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::*;

/// 时钟正在退出时的错误码：命令没有执行，等它退完重新启动后可以安全重发。
pub const EXITING: i64 = -32001;
pub const MAX_LINE: usize = 4 << 20;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// 数据文件夹。设置环境变量 CLOCKCOLA_DATA 可另开一套互不影响的实例（测试用）。
pub fn data_dir() -> PathBuf {
    match std::env::var_os("CLOCKCOLA_DATA") {
        Some(d) => d.into(),
        None => PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("ClockCola"),
    }
}
/// 实例名：管道、互斥量和窗口类共用。
pub fn instance() -> String {
    match std::env::var_os("CLOCKCOLA_DATA") {
        None => "ClockCola.v1".into(),
        Some(d) => {
            let h = d.to_string_lossy().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
            format!("ClockCola.v1.{h:016x}")
        }
    }
}
pub fn pipe_name() -> Vec<u16> {
    // 带上登录会话号：同一台电脑多个会话互不干扰
    let mut sid = 0;
    unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) };
    wide(&format!(r"\\.\pipe\{}.{sid}", instance()))
}

/// 管道的一端。
pub struct Conn {
    h: HANDLE,
    buf: Vec<u8>,
}
unsafe impl Send for Conn {}
impl Drop for Conn {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.h) };
    }
}
impl Conn {
    pub fn read_line(&mut self) -> io::Result<Option<String>> {
        let mut from = 0;
        loop {
            if let Some(i) = self.buf[from..].iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=from + i).collect();
                let s = String::from_utf8(line).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                return Ok(Some(s.trim().to_string()));
            }
            from = self.buf.len();
            if from > MAX_LINE {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let (mut chunk, mut n) = ([0u8; 4096], 0);
            if unsafe { ReadFile(self.h, chunk.as_mut_ptr(), 4096, &mut n, null_mut()) } == 0 {
                let e = unsafe { GetLastError() };
                return if e == ERROR_BROKEN_PIPE { Ok(None) } else { Err(io::Error::from_raw_os_error(e as i32)) };
            }
            self.buf.extend_from_slice(&chunk[..n as usize]);
        }
    }
    pub fn write_line(&mut self, s: &str) -> io::Result<()> {
        let mut data = Vec::with_capacity(s.len() + 1);
        data.extend_from_slice(s.as_bytes());
        data.push(b'\n');
        let mut at = 0;
        while at < data.len() {
            let mut n = 0;
            if unsafe { WriteFile(self.h, data[at..].as_ptr(), (data.len() - at) as u32, &mut n, null_mut()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            at += n as usize;
        }
        Ok(())
    }
    /// 等对方读完再断开，避免最后一条回复丢失。
    pub fn finish(self) {
        unsafe {
            FlushFileBuffers(self.h);
            DisconnectNamedPipe(self.h);
        }
    }
}

pub fn connect() -> io::Result<Conn> {
    let name = pipe_name();
    for _ in 0..20 {
        let h = unsafe {
            // SECURITY_IDENTIFICATION：服务端不能冒用本进程的身份
            CreateFileW(name.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, null_mut())
        };
        if h != INVALID_HANDLE_VALUE {
            return Ok(Conn { h, buf: Vec::new() });
        }
        if unsafe { GetLastError() } != ERROR_PIPE_BUSY {
            break;
        }
        unsafe { WaitNamedPipeW(name.as_ptr(), 100) };
    }
    Err(io::Error::last_os_error())
}

/// 只授权给当前用户的安全描述符。
fn owner_only() -> io::Result<PSECURITY_DESCRIPTOR> {
    unsafe {
        let mut tok: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = [0u64; 16];
        let mut n = 0;
        let ok = GetTokenInformation(tok, TokenUser, buf.as_mut_ptr() as *mut c_void, 128, &mut n);
        CloseHandle(tok);
        let mut text: *mut u16 = null_mut();
        if ok == 0 || ConvertSidToStringSidW((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text as _);
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        let sddl = wide(&format!("D:P(A;;GA;;;{sid})"));
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(sd)
    }
}

/// 循环接受连接，每个连接交给一个小栈线程。只在出错时返回。
pub fn serve(handler: fn(Conn)) -> io::Result<()> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: owner_only()?,
        bInheritHandle: 0,
    };
    let name = pipe_name();
    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        let h = unsafe {
            CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX | first,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 16, 4096, 4096, 0, &sa)
        };
        if h == INVALID_HANDLE_VALUE {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && first == 0 {
                // 16 个连接用满了，等有人断开
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            }
            return Err(e);
        }
        first = 0;
        let ok = unsafe { ConnectNamedPipe(h, null_mut()) } != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        let conn = Conn { h, buf: Vec::new() };
        if ok {
            let _ = std::thread::Builder::new().stack_size(128 << 10).spawn(move || handler(conn));
        }
    }
}

/// 启动一个独立的后台程序。不用标准库的 Command：它会让子进程继承调用方的管道，
/// 常驻的时钟就会一直占着，等 `cola` 输出结束的脚本和 AI 工具便永远等不到。
pub fn spawn_detached(exe: &std::path::Path, args: &str) -> io::Result<()> {
    unsafe {
        let mut cmd = wide(&format!("\"{}\" {args}", exe.display()));
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let app = wide(&exe.display().to_string());
        if CreateProcessW(app.as_ptr(), cmd.as_mut_ptr(), null(), null(), 0, DETACHED_PROCESS, null(), null(), &si, &mut pi) == 0 {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        Ok(())
    }
}
