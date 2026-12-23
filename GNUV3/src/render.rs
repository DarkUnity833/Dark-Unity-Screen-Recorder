// SPDX-License-Identifier: GPL-3.0-only
//! Кэшированный рендер оверлея: все тяжёлые буферы создаются один раз на снимок.
use super::*;
use std::collections::HashMap;
use windows::Win32::Graphics::Gdi::{CreateDIBSection, GdiFlush, GetClipBox, HBITMAP, HFONT, HGDIOBJ};

pub const SIZE_COUNT: usize = 5;
pub const PEN_W: [i32; SIZE_COUNT] = [2, 3, 5, 8, 12];
pub const MARKER_W: [i32; SIZE_COUNT] = [10, 16, 24, 34, 48];
pub const BLUR_BRUSH_W: [i32; SIZE_COUNT] = [14, 24, 36, 52, 72];
pub const BLUR_LEVEL: [i32; SIZE_COUNT] = [6, 9, 12, 18, 26];
pub const PIXEL_BLOCK: [i32; SIZE_COUNT] = [12, 18, 26, 36, 50];
pub const NUMBER_R: [i32; SIZE_COUNT] = [11, 14, 18, 24, 32];
pub const TEXT_H: [i32; SIZE_COUNT] = [16, 20, 28, 38, 52];

/// 32-битный DIB с прямым доступом к пикселям.
pub struct Dib {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Dib {
    fn new(w: i32, h: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(HDC::default());
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            let mut bits = null_mut();
            let Ok(bmp) = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bmp);
            Some(Self { dc, bmp, old, bits: bits.cast(), len: w as usize * h as usize * 4 })
        }
    }

    pub fn pixels(&mut self) -> &mut [u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.len)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    /// Снимок + все применённые аннотации.
    pub base: Dib,
    /// Затемнённый снимок (фон вне выделения).
    pub dim: Dib,
    pub back: Dib,
    blur: HashMap<i32, Vec<u8>>,
}

impl Canvas {
    pub fn new(frame: &CapturedFrame) -> Option<Self> {
        let (w, h) = (frame.width, frame.height);
        let mut base = Dib::new(w, h)?;
        let mut dim = Dib::new(w, h)?;
        let back = Dib::new(w, h)?;
        base.pixels().copy_from_slice(&frame.bgra);
        for (d, s) in dim.pixels().iter_mut().zip(frame.bgra.iter()) {
            *d = ((*s as u32 * 145) >> 8) as u8;
        }
        Some(Self { w, h, base, dim, back, blur: HashMap::new() })
    }

    /// Пересобирает слой: сначала блюр (по исходному снимку), поверх — рисунки.
    pub fn rebuild(&mut self, frame: &CapturedFrame, anns: &[Annotation]) {
        self.base.pixels().copy_from_slice(&frame.bgra);
        for a in anns {
            apply_blur(&mut self.base, &mut self.blur, frame, a, full_rect(self.w, self.h));
        }
        draw_annotations(self.base.dc, anns.iter());
    }

    /// Предпросмотр незаконченной фигуры поверх back-буфера.
    pub fn draw_draft(&mut self, frame: &CapturedFrame, a: &Annotation, clip: RECT) {
        if !apply_blur(&mut self.back, &mut self.blur, frame, a, clip) {
            draw_annotations(self.back.dc, std::iter::once(a));
        }
    }
}

pub fn full_rect(w: i32, h: i32) -> RECT {
    RECT { left: 0, top: 0, right: w, bottom: h }
}

pub fn intersect(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

pub fn union(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

pub fn inflate(r: RECT, p: i32) -> RECT {
    RECT { left: r.left - p, top: r.top - p, right: r.right + p, bottom: r.bottom + p }
}

/// Область, которую нужно перерисовать после изменения незаконченной фигуры.
pub fn draft_bounds(a: &Annotation) -> RECT {
    match a {
        // Для штрихов достаточно последнего отрезка.
        Annotation::Stroke { points, width, .. } | Annotation::BlurStroke { points, width, .. } => {
            let n = points.len();
            let (p, q) = (points[n.saturating_sub(2)], points[n - 1]);
            inflate(normalize_rect(p, q), *width + 2)
        }
        Annotation::Line { a, b, width, .. } => inflate(normalize_rect(*a, *b), *width + 2),
        Annotation::Arrow { a, b, width, .. } => inflate(normalize_rect(*a, *b), *width * 5 + 16),
        Annotation::Rect { rect, width, .. } | Annotation::Ellipse { rect, width, .. } => {
            inflate(*rect, *width + 2)
        }
        Annotation::BlurRect { rect, .. } | Annotation::Fill { rect, .. } => inflate(*rect, 2),
        Annotation::Number { pos, radius, .. } => inflate(normalize_rect(*pos, *pos), *radius + 2),
        Annotation::Text { pos, .. } => RECT { left: pos.x, top: pos.y, right: pos.x + 1200, bottom: pos.y + 140 },
    }
}

/// Быстрое сильное размытие: усреднение блоками f×f и плавное растяжение обратно.
fn make_blur(src: &[u8], w: usize, h: usize, f: usize) -> Vec<u8> {
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    let mut small = vec![0u8; sw * sh * 3];
    for sy in 0..sh {
        for sx in 0..sw {
            let (mut s, mut n) = ([0u32; 3], 0u32);
            for y in sy * f..((sy + 1) * f).min(h) {
                for x in sx * f..((sx + 1) * f).min(w) {
                    let i = (y * w + x) * 4;
                    for c in 0..3 {
                        s[c] += src[i + c] as u32;
                    }
                    n += 1;
                }
            }
            for c in 0..3 {
                small[(sy * sw + sx) * 3 + c] = (s[c] / n) as u8;
            }
        }
    }
    let axis = |p: usize, max: usize| {
        let v = ((p * 256 + 128) / f).saturating_sub(128);
        let i = (v / 256).min(max - 1);
        (i, (i + 1).min(max - 1), (v % 256) as u32)
    };
    let xs: Vec<_> = (0..w).map(|x| axis(x, sw)).collect();
    let mut out = vec![255u8; w * h * 4];
    for y in 0..h {
        let (y0, y1, fy) = axis(y, sh);
        for x in 0..w {
            let (x0, x1, fx) = xs[x];
            for c in 0..3 {
                let p = |x: usize, y: usize| small[(y * sw + x) * 3 + c] as u32;
                let top = p(x0, y0) * (256 - fx) + p(x1, y0) * fx;
                let bot = p(x0, y1) * (256 - fx) + p(x1, y1) * fx;
                out[(y * w + x) * 4 + c] = ((top * (256 - fy) + bot * fy) >> 16) as u8;
            }
        }
    }
    out
}

/// Крупная пикселизация: каждый блок f×f заливается своим средним цветом.
fn make_pixels(src: &[u8], w: usize, h: usize, f: usize) -> Vec<u8> {
    let mut out = vec![255u8; w * h * 4];
    for by in (0..h).step_by(f) {
        for bx in (0..w).step_by(f) {
            let (xe, ye) = ((bx + f).min(w), (by + f).min(h));
            let mut sum = [0u32; 3];
            for y in by..ye {
                for x in bx..xe {
                    for c in 0..3 {
                        sum[c] += src[(y * w + x) * 4 + c] as u32;
                    }
                }
            }
            let n = ((xe - bx) * (ye - by)) as u32;
            for y in by..ye {
                for x in bx..xe {
                    for c in 0..3 {
                        out[(y * w + x) * 4 + c] = (sum[c] / n) as u8;
                    }
                }
            }
        }
    }
    out
}

/// Возвращает false, если аннотация не является блюром.
fn apply_blur(
    dst: &mut Dib,
    cache: &mut HashMap<i32, Vec<u8>>,
    frame: &CapturedFrame,
    ann: &Annotation,
    clip: RECT,
) -> bool {
    let level = match ann {
        Annotation::BlurRect { level, .. } | Annotation::BlurStroke { level, .. } => *level,
        _ => return false,
    };
    let (w, h) = (frame.width, frame.height);
    let src = cache
        .entry(level)
        .or_insert_with(|| {
            let (w, h, f) = (w as usize, h as usize, level.unsigned_abs() as usize);
            if level < 0 {
                make_pixels(&frame.bgra, w, h, f)
            } else {
                make_blur(&frame.bgra, w, h, f)
            }
        });
    let clip = intersect(clip, full_rect(w, h));
    let px = dst.pixels();
    let mut copy = |x0: i32, x1: i32, y: i32| {
        if x1 > x0 {
            let a = (y * w + x0) as usize * 4;
            let b = (y * w + x1) as usize * 4;
            px[a..b].copy_from_slice(&src[a..b]);
        }
    };
    match ann {
        Annotation::BlurRect { rect, .. } => {
            let r = intersect(*rect, clip);
            for y in r.top..r.bottom {
                copy(r.left, r.right, y);
            }
        }
        Annotation::BlurStroke { points, width, .. } => {
            let rad = (*width / 2).max(1);
            for i in 0..points.len() {
                let (a, b) = (points[i.saturating_sub(1)], points[i]);
                let r = intersect(inflate(normalize_rect(a, b), rad), clip);
                let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
                let len2 = (dx * dx + dy * dy).max(1.0);
                for y in r.top..r.bottom {
                    for x in r.left..r.right {
                        let (ex, ey) = ((x - a.x) as f32, (y - a.y) as f32);
                        let t = ((ex * dx + ey * dy) / len2).clamp(0.0, 1.0);
                        let (qx, qy) = (ex - t * dx, ey - t * dy);
                        if qx * qx + qy * qy <= (rad * rad) as f32 {
                            copy(x, x + 1, y);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    true
}

pub unsafe fn make_font(height: i32) -> HFONT {
    CreateFontW(
        -height, 0, 0, 0, 600, 0, 0, 0,
        DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, 0, 0, 0, w!("Segoe UI"),
    )
}

pub unsafe fn draw_text(hdc: HDC, pos: POINT, text: &str, color: COLORREF, size: i32) {
    let font = make_font(size);
    let old = SelectObject(hdc, font);
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, color);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut r = RECT { left: pos.x, top: pos.y, right: pos.x + 1200, bottom: pos.y + 140 };
    let _ = DrawTextW(hdc, &mut wide, &mut r, DT_LEFT | DT_NOCLIP);
    SelectObject(hdc, old);
    let _ = DeleteObject(font);
}

unsafe fn polyline(hdc: HDC, points: &[POINT], color: COLORREF, width: i32, dx: i32, dy: i32) {
    let pen = CreatePen(PS_SOLID, width, color);
    let old = SelectObject(hdc, pen);
    let mut pts: Vec<POINT> = points.iter().map(|p| POINT { x: p.x - dx, y: p.y - dy }).collect();
    if pts.len() == 1 {
        pts.push(POINT { x: pts[0].x + 1, y: pts[0].y });
    }
    let _ = windows::Win32::Graphics::Gdi::Polyline(hdc, &pts);
    SelectObject(hdc, old);
    let _ = DeleteObject(pen);
}

/// Настоящий маркер: копия фона + штрих, смешанные с фоном. Нетронутые пиксели не меняются.
unsafe fn draw_marker(hdc: HDC, points: &[POINT], color: COLORREF, width: i32) {
    let Some(first) = points.first() else { return };
    let mut r = normalize_rect(*first, *first);
    for p in points {
        r = union(r, normalize_rect(*p, *p));
    }
    r = inflate(r, width);
    let mut clip = RECT::default();
    let _ = GetClipBox(hdc, &mut clip);
    r = intersect(r, clip);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return;
    }
    let tmp = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let old = SelectObject(tmp, bmp);
    let _ = BitBlt(tmp, 0, 0, w, h, hdc, r.left, r.top, SRCCOPY);
    polyline(tmp, points, color, width, r.left, r.top);
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 110,
        AlphaFormat: 0,
    };
    let _ = AlphaBlend(hdc, r.left, r.top, w, h, tmp, 0, 0, w, h, blend);
    SelectObject(tmp, old);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(tmp);
}

unsafe fn draw_number(hdc: HDC, pos: POINT, n: usize, color: COLORREF, radius: i32) {
    let br = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 2, rgb(255, 255, 255));
    let old_br = SelectObject(hdc, br);
    let old_pen = SelectObject(hdc, pen);
    let mut r = inflate(normalize_rect(pos, pos), radius);
    let _ = Ellipse(hdc, r.left, r.top, r.right, r.bottom);
    SelectObject(hdc, old_br);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(br);
    let _ = DeleteObject(pen);
    // Цвет цифры по яркости круга
    let c = color.0;
    let light = ((c & 255) * 3 + ((c >> 8) & 255) * 6 + ((c >> 16) & 255)) / 10 > 150;
    let font = make_font(radius * 4 / 3);
    let old = SelectObject(hdc, font);
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, if light { rgb(17, 24, 39) } else { rgb(255, 255, 255) });
    let mut wide: Vec<u16> = n.to_string().encode_utf16().collect();
    let _ = DrawTextW(hdc, &mut wide, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(hdc, old);
    let _ = DeleteObject(font);
}

pub fn draw_annotations<'a>(hdc: HDC, anns: impl Iterator<Item = &'a Annotation>) {
    unsafe {
        for ann in anns {
            match ann {
                Annotation::Stroke { points, color, width, marker } => {
                    if *marker {
                        draw_marker(hdc, points, *color, *width);
                    } else {
                        polyline(hdc, points, *color, *width, 0, 0);
                    }
                }
                Annotation::Line { a, b, color, width } => polyline(hdc, &[*a, *b], *color, *width, 0, 0),
                Annotation::Arrow { a, b, color, width } => draw_arrow_gdi(hdc, *a, *b, *color, *width),
                Annotation::Rect { rect, color, width } | Annotation::Ellipse { rect, color, width } => {
                    let pen = CreatePen(PS_SOLID, *width, *color);
                    let old_pen = SelectObject(hdc, pen);
                    let old_br = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                    if matches!(ann, Annotation::Rect { .. }) {
                        let _ = Rectangle(hdc, rect.left, rect.top, rect.right, rect.bottom);
                    } else {
                        let _ = Ellipse(hdc, rect.left, rect.top, rect.right, rect.bottom);
                    }
                    SelectObject(hdc, old_br);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(pen);
                }
                Annotation::Text { pos, text, color, size } => draw_text(hdc, *pos, text, *color, *size),
                Annotation::Fill { rect, color } => {
                    let br = CreateSolidBrush(*color);
                    FillRect(hdc, rect, br);
                    let _ = DeleteObject(br);
                }
                Annotation::Number { pos, n, color, radius } => draw_number(hdc, *pos, *n, *color, *radius),
                Annotation::BlurRect { .. } | Annotation::BlurStroke { .. } => {}
            }
        }
    }
}
