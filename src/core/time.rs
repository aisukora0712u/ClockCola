//! 时间与时区。时区规则全部取自 Windows（随系统更新），不自带时区数据库。
//! 约定：所有时刻都是 UTC 毫秒（i64）。
use crate::ipc::wide;
use std::mem::zeroed;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY};
use windows_sys::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};
use windows_sys::Win32::System::Time::*;

pub type Tz = DYNAMIC_TIME_ZONE_INFORMATION;
pub const SEC: i64 = 1000;
pub const MIN: i64 = 60 * SEC;
pub const HOUR: i64 = 60 * MIN;
pub const DAY: i64 = 24 * HOUR;

pub fn now_ms() -> i64 {
    let mut ft: FILETIME = unsafe { zeroed() };
    unsafe { GetSystemTimeAsFileTime(&mut ft) };
    let t = ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64;
    t / 10_000 - 11_644_473_600_000
}

/// 不受用户改系统时间影响的时钟（包含睡眠时间）。
pub fn tick_ms() -> i64 {
    unsafe { GetTickCount64() as i64 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Civil {
    pub y: i32,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

/// 1970-01-01 起的天数（Howard Hinnant 算法）。
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m as i64 + 9) % 12) + 2) / 5 + d as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}

impl Civil {
    /// 把日期时间当作 UTC 解释。
    pub fn as_ms(&self) -> i64 {
        days_from_civil(self.y, self.mo, self.d) * DAY
            + self.h as i64 * HOUR
            + self.mi as i64 * MIN
            + self.s as i64 * SEC
    }
    pub fn from_ms(ms: i64) -> Civil {
        let (y, mo, d) = civil_from_days(ms.div_euclid(DAY));
        let r = ms.rem_euclid(DAY) / SEC;
        Civil { y, mo, d, h: (r / 3600) as u32, mi: (r / 60 % 60) as u32, s: (r % 60) as u32 }
    }
    /// 0 = 周日
    pub fn weekday(&self) -> u32 {
        (days_from_civil(self.y, self.mo, self.d) + 4).rem_euclid(7) as u32
    }
    pub fn date_key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.mo, self.d)
    }
    pub fn valid(&self) -> bool {
        (1970..=2999).contains(&self.y)
            && (1..=12).contains(&self.mo)
            && self.d >= 1
            && self.d <= days_in_month(self.y, self.mo)
            && self.h < 24
            && self.mi < 60
            && self.s < 60
    }
}

fn to_sys(c: &Civil) -> SYSTEMTIME {
    SYSTEMTIME {
        wYear: c.y as u16,
        wMonth: c.mo as u16,
        wDayOfWeek: c.weekday() as u16,
        wDay: c.d as u16,
        wHour: c.h as u16,
        wMinute: c.mi as u16,
        wSecond: c.s as u16,
        wMilliseconds: 0,
    }
}
fn from_sys(s: &SYSTEMTIME) -> Civil {
    Civil {
        y: s.wYear as i32,
        mo: s.wMonth as u32,
        d: s.wDay as u32,
        h: s.wHour as u32,
        mi: s.wMinute as u32,
        s: s.wSecond as u32,
    }
}
fn tz_ptr(tz: Option<&Tz>) -> *const Tz {
    tz.map_or(std::ptr::null(), |t| t as *const _)
}

/// UTC 毫秒 → 当地日期时间；`tz` 为 None 表示本机时区。
pub fn local(ms: i64, tz: Option<&Tz>) -> Civil {
    let utc = Civil::from_ms(ms);
    let mut out: SYSTEMTIME = unsafe { zeroed() };
    let ok = unsafe { SystemTimeToTzSpecificLocalTimeEx(tz_ptr(tz), &to_sys(&utc), &mut out) };
    if ok == 0 { utc } else { from_sys(&out) }
}

/// 本机时区的日期时间 → UTC 毫秒。
pub fn to_utc(c: &Civil) -> i64 {
    let mut out: SYSTEMTIME = unsafe { zeroed() };
    let ok = unsafe { TzSpecificLocalTimeToSystemTimeEx(std::ptr::null(), &to_sys(c), &mut out) };
    if ok == 0 { c.as_ms() } else { from_sys(&out).as_ms() }
}

/// 该时区在此刻相对 UTC 的分钟数。
pub fn offset_min(ms: i64, tz: Option<&Tz>) -> i64 {
    (local(ms, tz).as_ms() - ms.div_euclid(SEC) * SEC) / MIN
}

/// 按 Windows 时区标识（如 "Tokyo Standard Time"）取规则；多个候选用 | 分隔，取第一个存在的。
/// 结果缓存到进程结束。
pub fn find_tz(ids: &str) -> Option<Tz> {
    static CACHE: Mutex<Vec<(String, Option<Tz>)>> = Mutex::new(Vec::new());
    let mut c = CACHE.lock().unwrap();
    if let Some(e) = c.iter().find(|e| e.0 == ids) {
        return e.1;
    }
    let t = ids.split('|').find_map(read_tz);
    c.push((ids.into(), t));
    t
}
/// 直接读注册表里的这一条。用系统接口逐个枚举要几十毫秒，会让世界时钟页卡一下。
/// 各年份不同的夏令时规则由系统按 TimeZoneKeyName 自动查。
fn read_tz(id: &str) -> Option<Tz> {
    // 注册表里 TZI 的布局：偏移、标准时偏移、夏令时偏移、两个切换日期
    let mut raw = [0u8; 44];
    let mut n = raw.len() as u32;
    let key = wide(&format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{id}"));
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide("TZI").as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), raw.as_mut_ptr() as _, &mut n)
    };
    if r != 0 || n != 44 {
        return None;
    }
    let int = |i: usize| i32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    let date = |i: usize| {
        let w = |k: usize| u16::from_le_bytes([raw[i + k * 2], raw[i + k * 2 + 1]]);
        SYSTEMTIME { wYear: w(0), wMonth: w(1), wDayOfWeek: w(2), wDay: w(3), wHour: w(4), wMinute: w(5), wSecond: w(6), wMilliseconds: w(7) }
    };
    let mut t: Tz = unsafe { zeroed() };
    (t.Bias, t.StandardBias, t.DaylightBias) = (int(0), int(4), int(8));
    (t.StandardDate, t.DaylightDate) = (date(12), date(28));
    let name: Vec<u16> = id.encode_utf16().collect();
    t.TimeZoneKeyName.get_mut(..name.len())?.copy_from_slice(&name);
    Some(t)
}

/// 倒计时显示：向上取整到秒，小时不进位到天（"200:00:00"）。
pub fn hms(ms: i64) -> String {
    let s = (ms.max(0) + SEC - 1) / SEC;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// "2 天 5 小时" / "5 小时 12 分" / "12 分钟" / "不到 1 分钟"
pub fn span(ms: i64) -> String {
    let m = ms.max(0) / MIN;
    let (d, h, mi) = (m / 1440, m / 60 % 24, m % 60);
    match (d, h, mi) {
        (0, 0, 0) => "不到 1 分钟".into(),
        (0, 0, _) => format!("{mi} 分钟"),
        (0, _, 0) => format!("{h} 小时"),
        (0, _, _) => format!("{h} 小时 {mi} 分"),
        (_, 0, _) => format!("{d} 天"),
        _ => format!("{d} 天 {h} 小时"),
    }
}

/// 解析时长："1h30m"、"25m"、"90s"、"1:30:00"、"5:00"（分:秒）、纯数字（秒）。
pub fn parse_duration(s: &str) -> Option<i64> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let p: Vec<i64> = s.split(':').map(|x| x.parse().ok().filter(|v| *v >= 0)).collect::<Option<_>>()?;
        let sec = match p[..] {
            [m, s] if s < 60 => m.checked_mul(60)?.checked_add(s)?,
            [h, m, s] if m < 60 && s < 60 => h.checked_mul(3600)?.checked_add(m * 60 + s)?,
            _ => return None,
        };
        return sec.checked_mul(SEC);
    }
    if let Ok(n) = s.parse::<i64>() {
        return if n >= 0 { n.checked_mul(SEC) } else { None };
    }
    let (mut total, mut num) = (0f64, String::new());
    for c in s.chars() {
        match c {
            '0'..='9' | '.' => num.push(c),
            ' ' => {}
            'd' | 'h' | 'm' | 's' => {
                let unit = match c { 'd' => DAY, 'h' => HOUR, 'm' => MIN, _ => SEC };
                total += num.parse::<f64>().ok()? * unit as f64;
                num.clear();
            }
            _ => return None,
        }
    }
    if num.is_empty() && total < 1e14 { Some(total as i64) } else { None }
}

/// 解析时刻。带时区的按时区；不带的按本机时区；只有日期的视为当天结束（次日 0 点）。
pub fn parse_when(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, rest) = if s.len() > 10 && s.is_char_boundary(10) { (&s[..10], &s[11..]) } else { (s, "") };
    let p: Vec<u32> = date.split('-').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [y, mo, d] = p[..] else { return None };
    let mut c = Civil { y: y as i32, mo, d, h: 0, mi: 0, s: 0 };
    if !c.valid() {
        return None;
    }
    if rest.is_empty() {
        let (y, mo, d) = civil_from_days(days_from_civil(c.y, c.mo, c.d) + 1);
        return Some(to_utc(&Civil { y, mo, d, h: 0, mi: 0, s: 0 }));
    }
    let (clock, zone) = match rest.find(['Z', 'z', '+', '-']) {
        Some(i) => (&rest[..i], Some(&rest[i..])),
        None => (rest, None),
    };
    let t: Vec<u32> = clock.split('.').next()?.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    match t[..] {
        [h, mi] => (c.h, c.mi) = (h, mi),
        [h, mi, s] => (c.h, c.mi, c.s) = (h, mi, s),
        _ => return None,
    }
    if !c.valid() {
        return None;
    }
    match zone {
        None => Some(to_utc(&c)),
        Some("Z") | Some("z") => Some(c.as_ms()),
        Some(z) => {
            let sign = if z.starts_with('-') { -1 } else { 1 };
            let digits: String = z[1..].chars().filter(|c| *c != ':').collect();
            if digits.len() != 4 {
                return None;
            }
            let n: i64 = digits.parse().ok()?;
            Some(c.as_ms() - sign * (n / 100 * HOUR + n % 100 * MIN))
        }
    }
}

/// 本机时区的 RFC 3339 文本，供接口输出。
pub fn iso(ms: i64) -> String {
    let c = local(ms, None);
    let o = offset_min(ms, None);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
        c.y, c.mo, c.d, c.h, c.mi, c.s,
        if o < 0 { '-' } else { '+' },
        o.abs() / 60,
        o.abs() % 60
    )
}

/// 本机当前时区的 Windows 标识
pub fn local_tz_id() -> String {
    let mut t: Tz = unsafe { zeroed() };
    unsafe { GetDynamicTimeZoneInformation(&mut t) };
    let n = t.TimeZoneKeyName.iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf16_lossy(&t.TimeZoneKeyName[..n])
}
