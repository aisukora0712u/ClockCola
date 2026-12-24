//! 绘制。界面先生成一张图元清单（`Item`），再由 `Renderer` 画到窗口。
//! 两次清单逐项比较，只重画有变化的矩形。
//! 省内存的关键：合成用的位图按需分配，最多 `CAP` 个像素（2 MB）。局部刷新（走秒、拖拽、悬停）
//! 一次贴完，不会看到画了一半的画面；整窗重画时才自上而下分段贴。
use clockcola::ipc::wide;
use std::collections::HashMap;
use std::mem::zeroed;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL, HICON};

const CAP: i32 = 1 << 19;

/// 0xAARRGGBB
pub type Color = u32;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct RectI {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}
impl RectI {
    pub fn and(self, o: RectI) -> RectI {
        RectI { l: self.l.max(o.l), t: self.t.max(o.t), r: self.r.min(o.r), b: self.b.min(o.b) }
    }
    pub fn empty(&self) -> bool {
        self.l >= self.r || self.t >= self.b
    }
    pub fn win(&self) -> RECT {
        RECT { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Text,
    Bold,
    /// 大号数字，半粗
    Num,
    /// 大号数字，常规
    NumThin,
    Icon,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
    /// 居中、自动换行
    Wrap,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Fill { r: [f32; 4], rad: f32, c: Color },
    Stroke { r: [f32; 4], rad: f32, w: f32, c: Color },
    /// 圆弧，角度从 12 点方向顺时针，弧度制，两端圆头
    Arc { cx: f32, cy: f32, rad: f32, w: f32, start: f32, sweep: f32, c: Color },
    Line { a: [f32; 2], b: [f32; 2], w: f32, c: Color },
    /// `tab`：数字等宽排版，走秒时不左右抖动
    Text { s: String, face: Face, px: i32, c: Color, align: Align, tab: bool },
    Icon { h: usize, px: i32 },
    /// 世界地图。sun = 太阳直射点（经度、纬度，度）；c = 白天陆地、夜晚陆地、白天海洋、夜晚海洋
    Map { sun: [f32; 2], c: [Color; 4] },
}
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub bounds: RectI,
    pub clip: RectI,
    pub shape: Shape,
}

/// 地图显示的纬度范围（不含南极洲）
pub const MAP_LAT: (f32, f32) = (84.0, -58.0);
static LAND: &[u8] = include_bytes!("../../assets/land.bin");

struct Band {
    px: *mut u32,
    stride: i32,
    /// 这一段在窗口里的位置
    at: RectI,
}
impl Band {
    fn row(&mut self, y: i32, l: i32, r: i32) -> &mut [u32] {
        debug_assert!(y >= self.at.t && y < self.at.b && l >= self.at.l && r <= self.at.r && l <= r);
        unsafe {
            let p = self.px.offset(((y - self.at.t) * self.stride + l - self.at.l) as isize);
            std::slice::from_raw_parts_mut(p, (r - l) as usize)
        }
    }
}
fn mix(d: u32, c: Color, cov: f32) -> u32 {
    let a = ((c >> 24) as f32 * cov.clamp(0.0, 1.0) * (256.0 / 255.0)) as u32;
    let rb = ((c & 0xff00ff) * a + (d & 0xff00ff) * (256 - a)) >> 8 & 0xff00ff;
    let g = ((c & 0xff00) * a + (d & 0xff00) * (256 - a)) >> 8 & 0xff00;
    rb | g
}
fn span(row: &mut [u32], c: Color, cov: f32) {
    if c >> 24 == 255 && cov >= 1.0 {
        row.fill(c & 0xffffff);
    } else if cov > 0.0 {
        row.iter_mut().for_each(|p| *p = mix(*p, c, cov));
    }
}
fn rounded(x: f32, y: f32, r: &[f32; 4], rad: f32) -> f32 {
    let (hx, hy) = ((r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0);
    let qx = (x - r[0] - hx).abs() - hx + rad;
    let qy = (y - r[1] - hy).abs() - hy + rad;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad
}

fn fill(b: &mut Band, clip: RectI, r: &[f32; 4], rad: f32, c: Color) {
    let rad = rad.min((r[2] - r[0]) / 2.0).min((r[3] - r[1]) / 2.0);
    // 中间一段每行都是满的，只有左右圆角附近需要逐点算
    let (ml, mr) = ((r[0] + rad).ceil() as i32, (r[2] - rad).floor() as i32);
    let (ml, mr) = (ml.clamp(clip.l, clip.r), mr.clamp(clip.l, clip.r).max(ml.clamp(clip.l, clip.r)));
    for y in clip.t..clip.b {
        let fy = y as f32 + 0.5;
        let cy = ((fy + 0.5).min(r[3]) - (fy - 0.5).max(r[1])).clamp(0.0, 1.0);
        span(b.row(y, ml, mr), c, cy);
        for (l, e) in [(clip.l, ml), (mr, clip.r)] {
            for (i, p) in b.row(y, l, e).iter_mut().enumerate() {
                let cov = 0.5 - rounded((l + i as i32) as f32 + 0.5, fy, r, rad);
                if cov > 0.0 {
                    *p = mix(*p, c, cov);
                }
            }
        }
    }
}
fn stroke(b: &mut Band, clip: RectI, r: &[f32; 4], rad: f32, w: f32, c: Color) {
    for y in clip.t..clip.b {
        let fy = y as f32 + 0.5;
        let edge = rad + w + 1.0;
        let side = fy > r[1] + edge && fy < r[3] - edge;
        let mut x = clip.l;
        while x < clip.r {
            let fx = x as f32 + 0.5;
            if side && fx > r[0] + w + 1.0 && fx < r[2] - w - 1.0 {
                x = ((r[2] - w - 1.0) as i32).max(x + 1);
                continue;
            }
            let d = rounded(fx, fy, r, rad);
            let cov = 0.5 - ((d + w / 2.0).abs() - w / 2.0);
            if cov > 0.0 {
                let p = &mut b.row(y, x, x + 1)[0];
                *p = mix(*p, c, cov);
            }
            x += 1;
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn arc(b: &mut Band, clip: RectI, cx: f32, cy: f32, rad: f32, w: f32, start: f32, sweep: f32, c: Color) {
    use std::f32::consts::TAU;
    let cap = |t: f32| (cx + rad * t.sin(), cy - rad * t.cos());
    let (p0, p1) = (cap(start), cap(start + sweep));
    let inner = (rad - w / 2.0 - 1.5).max(0.0);
    for y in clip.t..clip.b {
        let dy = y as f32 + 0.5 - cy;
        // 跳过环内的空洞
        let hole = if dy.abs() < inner { (inner * inner - dy * dy).sqrt() } else { 0.0 };
        for (i, p) in b.row(y, clip.l, clip.r).iter_mut().enumerate() {
            let dx = (clip.l + i as i32) as f32 + 0.5 - cx;
            if dx.abs() < hole {
                continue;
            }
            let ring = (dx.hypot(dy) - rad).abs() - w / 2.0;
            if ring > 0.5 {
                continue;
            }
            let d = if sweep >= TAU || (dx.atan2(-dy) - start).rem_euclid(TAU) <= sweep {
                ring
            } else {
                let near = |q: (f32, f32)| (dx + cx - q.0).hypot(dy + cy - q.1);
                near(p0).min(near(p1)) - w / 2.0
            };
            if d < 0.5 {
                *p = mix(*p, c, 0.5 - d);
            }
        }
    }
}
fn line(b: &mut Band, clip: RectI, a: &[f32; 2], e: &[f32; 2], w: f32, c: Color) {
    let (vx, vy) = (e[0] - a[0], e[1] - a[1]);
    let len2 = (vx * vx + vy * vy).max(1e-6);
    for y in clip.t..clip.b {
        for (i, p) in b.row(y, clip.l, clip.r).iter_mut().enumerate() {
            let (px, py) = ((clip.l + i as i32) as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
            let t = ((px * vx + py * vy) / len2).clamp(0.0, 1.0);
            let d = (px - t * vx).hypot(py - t * vy) - w / 2.0;
            if d < 0.5 {
                *p = mix(*p, c, 0.5 - d);
            }
        }
    }
}

/// 陆地轮廓的一圈：点在 LAND 里的偏移、点数、纬度范围
struct Ring {
    at: usize,
    n: usize,
    lo: f32,
    hi: f32,
}
fn land_pt(at: usize, i: usize) -> (f32, f32) {
    let v = |k: usize| i16::from_le_bytes([LAND[k], LAND[k + 1]]) as f32 / 100.0;
    (v(at + i * 4), v(at + i * 4 + 2))
}
fn land_rings() -> Vec<Ring> {
    let (mut out, mut p) = (Vec::new(), 0);
    while p < LAND.len() {
        let n = u16::from_le_bytes([LAND[p], LAND[p + 1]]) as usize;
        let at = p + 2;
        let lat = |i| land_pt(at, i).1;
        let lo = (0..n).map(lat).fold(90.0, f32::min);
        let hi = (0..n).map(lat).fold(-90.0, f32::max);
        out.push(Ring { at, n, lo, hi });
        p = at + n * 4;
    }
    out
}
fn map(b: &mut Band, clip: RectI, r: RectI, rings: &[Ring], sun: &[f32; 2], c: &[Color; 4]) {
    const SUB: usize = 3;
    let (w, h) = ((r.r - r.l) as f32, (r.b - r.t) as f32);
    let n = (clip.r - clip.l) as usize;
    let (mut cov, mut xs) = (vec![0f32; n], Vec::<f32>::new());
    let lat_at = |y: f32| MAP_LAT.0 + (MAP_LAT.1 - MAP_LAT.0) * (y - r.t as f32) / h;
    let (sd, cd) = sun[1].to_radians().sin_cos();
    let hour: Vec<f32> = (0..n)
        .map(|i| (((clip.l - r.l) as f32 + i as f32 + 0.5) / w * 360.0 - 180.0 - sun[0]).to_radians().cos())
        .collect();
    for y in clip.t..clip.b {
        cov.fill(0.0);
        for s in 0..SUB {
            let lat = lat_at(y as f32 + (s as f32 + 0.5) / SUB as f32);
            for g in rings.iter().filter(|g| lat >= g.lo && lat <= g.hi) {
                xs.clear();
                let mut a = land_pt(g.at, g.n - 1);
                for i in 0..g.n {
                    let e = land_pt(g.at, i);
                    if (a.1 > lat) != (e.1 > lat) {
                        let lon = a.0 + (lat - a.1) / (e.1 - a.1) * (e.0 - a.0);
                        xs.push((lon + 180.0) / 360.0 * w - (clip.l - r.l) as f32);
                    }
                    a = e;
                }
                xs.sort_by(f32::total_cmp);
                for p in xs.chunks_exact(2) {
                    let (x0, x1) = (p[0].max(0.0), p[1].min(n as f32));
                    let mut i = x0 as usize;
                    while (i as f32) < x1 {
                        cov[i] += (x1.min(i as f32 + 1.0) - x0.max(i as f32)) / SUB as f32;
                        i += 1;
                    }
                }
            }
        }
        let (sl, cl) = lat_at(y as f32 + 0.5).to_radians().sin_cos();
        for (i, p) in b.row(y, clip.l, clip.r).iter_mut().enumerate() {
            // 太阳高度角的正弦：0 附近是晨昏线，做一段柔和过渡
            let t = ((sl * sd + cl * cd * hour[i] + 0.10) / 0.20).clamp(0.0, 1.0);
            let day = t * t * (3.0 - 2.0 * t);
            let sea = mix(c[3], c[2], day);
            *p = mix(sea, mix(c[1], c[0], day) | 0xff000000, cov[i]);
        }
    }
}

pub struct Renderer {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    rows: i32,
    fonts: HashMap<(Face, i32), HFONT>,
    rings: Vec<Ring>,
}
impl Renderer {
    pub fn new() -> Renderer {
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        unsafe { SetBkMode(dc, TRANSPARENT as i32) };
        Renderer { dc, bmp: null_mut(), old: null_mut(), bits: null_mut(), width: 0, rows: 0, fonts: HashMap::new(), rings: Vec::new() }
    }
    /// 窗口隐藏时释放位图、字体和地图索引。
    pub fn release(&mut self) {
        unsafe {
            SelectObject(self.dc, GetStockObject(SYSTEM_FONT));
            self.drop_bitmap();
            self.fonts.drain().for_each(|(_, f)| {
                DeleteObject(f);
            });
        }
        self.rings = Vec::new();
        self.fonts.shrink_to_fit();
    }
    unsafe fn drop_bitmap(&mut self) {
        if !self.bmp.is_null() {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            self.bmp = null_mut();
            (self.width, self.rows) = (0, 0);
        }
    }
    pub fn font(&mut self, face: Face, px: i32) -> HFONT {
        *self.fonts.entry((face, px)).or_insert_with(|| {
            let (name, weight) = match face {
                Face::Text => ("Microsoft YaHei UI", 400),
                Face::Bold => ("Microsoft YaHei UI", 700),
                Face::Num => ("Segoe UI Variable Display Semib", 600),
                Face::NumThin => ("Segoe UI Variable Display", 400),
                Face::Icon => ("Segoe Fluent Icons", 400),
            };
            // 小字用 ClearType；大字和图标用灰度，曲线更圆滑
            let q = if px < 30 && face != Face::Icon { CLEARTYPE_NATURAL_QUALITY } else { ANTIALIASED_QUALITY as u32 };
            unsafe { CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, q, 0, wide(name).as_ptr()) }
        })
    }
    /// 文字宽度（物理像素）
    pub fn text_w(&mut self, s: &str, face: Face, px: i32) -> i32 {
        if s.is_empty() {
            return 0;
        }
        let f = self.font(face, px);
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut sz: SIZE = unsafe { zeroed() };
        unsafe {
            SelectObject(self.dc, f);
            GetTextExtentPoint32W(self.dc, t.as_ptr(), t.len() as i32, &mut sz);
        }
        sz.cx
    }

    unsafe fn text(&mut self, r: &RectI, s: &str, face: Face, px: i32, c: Color, align: Align, tab: bool) {
        let f = self.font(face, px);
        SelectObject(self.dc, f);
        SetTextColor(self.dc, (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff);
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut rc = r.win();
        if !tab {
            let f = match align {
                Align::Left => DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                Align::Center => DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                Align::Right => DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                Align::Wrap => DT_CENTER | DT_WORDBREAK,
            };
            DrawTextW(self.dc, t.as_ptr(), t.len() as i32, &mut rc, f | DT_NOPREFIX);
            return;
        }
        // 所有数字用同一宽度，数字在格内居中
        let mut w = [0i32; 10];
        GetCharWidth32W(self.dc, '0' as u32, '9' as u32, w.as_mut_ptr());
        let cell = *w.iter().max().unwrap();
        let adv: Vec<(i32, i32)> = t.iter().map(|&ch| match (ch as u32).wrapping_sub(48) {
            d @ 0..=9 => ((cell - w[d as usize]) / 2, cell),
            _ => {
                let mut o = 0;
                GetCharWidth32W(self.dc, ch as u32, ch as u32, &mut o);
                (0, o)
            }
        }).collect();
        let total: i32 = adv.iter().map(|a| a.1).sum();
        let mut tm: TEXTMETRICW = zeroed();
        GetTextMetricsW(self.dc, &mut tm);
        let y = (r.t + r.b - tm.tmHeight) / 2;
        let mut x = match align {
            Align::Left => r.l,
            Align::Right => r.r - total,
            _ => (r.l + r.r - total) / 2,
        };
        for (ch, (dx, a)) in t.iter().zip(adv) {
            ExtTextOutW(self.dc, x + dx, y, 0, std::ptr::null(), ch, 1, std::ptr::null());
            x += a;
        }
    }

    /// 把清单里与 `dirty` 相交的部分画到 `target`。
    pub fn paint(&mut self, target: HDC, dirty: RectI, bg: Color, items: &[Item]) {
        if dirty.empty() {
            return;
        }
        let w = dirty.r - dirty.l;
        unsafe {
            let need = |width: i32| (dirty.b - dirty.t).min(CAP / width).max(1);
            if w > self.width || need(self.width) > self.rows {
                let width = w.max(self.width);
                let rows = need(width).max(self.rows.min(CAP / width));
                self.drop_bitmap();
                let mut bi: BITMAPINFO = zeroed();
                bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = width;
                bi.bmiHeader.biHeight = -rows;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                let mut bits = null_mut();
                self.bmp = CreateDIBSection(self.dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if self.bmp.is_null() {
                    return;
                }
                self.bits = bits as *mut u32;
                self.old = SelectObject(self.dc, self.bmp);
                (self.width, self.rows) = (width, rows);
            }
            let mut y = dirty.t;
            while y < dirty.b {
                let at = RectI { t: y, b: (y + self.rows).min(dirty.b), ..dirty };
                let mut b = Band { px: self.bits, stride: self.width, at };
                GdiFlush();
                for yy in at.t..at.b {
                    b.row(yy, at.l, at.r).fill(bg & 0xffffff);
                }
                SetViewportOrgEx(self.dc, -at.l, -at.t, null_mut());
                let mut gdi = false;
                for it in items {
                    let clip = it.bounds.and(it.clip).and(at);
                    if clip.empty() {
                        continue;
                    }
                    let is_gdi = matches!(it.shape, Shape::Text { .. } | Shape::Icon { .. });
                    if gdi && !is_gdi {
                        GdiFlush();
                    }
                    gdi = is_gdi;
                    match &it.shape {
                        Shape::Fill { r, rad, c } => fill(&mut b, clip, r, *rad, *c),
                        Shape::Stroke { r, rad, w, c } => stroke(&mut b, clip, r, *rad, *w, *c),
                        Shape::Arc { cx, cy, rad, w, start, sweep, c } => arc(&mut b, clip, *cx, *cy, *rad, *w, *start, *sweep, *c),
                        Shape::Line { a, b: e, w, c } => line(&mut b, clip, a, e, *w, *c),
                        Shape::Map { sun, c } => {
                            if self.rings.is_empty() {
                                self.rings = land_rings();
                            }
                            map(&mut b, clip, it.bounds, &self.rings, sun, c)
                        }
                        Shape::Text { .. } | Shape::Icon { .. } => {
                            SelectClipRgn(self.dc, null_mut());
                            IntersectClipRect(self.dc, clip.l, clip.t, clip.r, clip.b);
                            match &it.shape {
                                Shape::Text { s, face, px, c, align, tab } => self.text(&it.bounds, s, *face, *px, *c, *align, *tab),
                                Shape::Icon { h, px } => {
                                    DrawIconEx(self.dc, it.bounds.l, it.bounds.t, *h as HICON, *px, *px, 0, null_mut(), DI_NORMAL);
                                }
                                _ => {}
                            }
                            SelectClipRgn(self.dc, null_mut());
                        }
                    }
                }
                SetViewportOrgEx(self.dc, 0, 0, null_mut());
                BitBlt(target, at.l, at.t, w, at.b - at.t, self.dc, 0, 0, SRCCOPY);
                y += self.rows;
            }
        }
    }
}
