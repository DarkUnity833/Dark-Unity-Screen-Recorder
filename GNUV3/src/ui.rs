// SPDX-License-Identifier: GPL-3.0-only
//! Масштаб интерфейса под DPI монитора.
use super::*;
use windows::Win32::Graphics::Gdi::{
    ModifyWorldTransform, SetGraphicsMode, SetWorldTransform, GM_ADVANCED, GM_COMPATIBLE, MWT_IDENTITY, XFORM,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

pub fn scale_for(rect: RECT) -> f32 {
    unsafe {
        let mon = MonitorFromRect(&rect, MONITOR_DEFAULTTOPRIMARY);
        let (mut x, mut y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (x as f32 / 96.0).clamp(1.0, 4.0)
    }
}

pub fn sc(v: i32, s: f32) -> i32 {
    (v as f32 * s).round() as i32
}

pub fn unscale(p: POINT, s: f32) -> POINT {
    POINT { x: (p.x as f32 / s).round() as i32, y: (p.y as f32 / s).round() as i32 }
}

/// Дальше всё рисуется в «логических» пикселях и увеличивается вместе со шрифтами.
pub unsafe fn begin(hdc: HDC, s: f32) {
    SetGraphicsMode(hdc, GM_ADVANCED);
    let m = XFORM { eM11: s, eM12: 0.0, eM21: 0.0, eM22: s, eDx: 0.0, eDy: 0.0 };
    let _ = SetWorldTransform(hdc, &m);
}

pub unsafe fn end(hdc: HDC) {
    let _ = ModifyWorldTransform(hdc, None, MWT_IDENTITY);
    SetGraphicsMode(hdc, GM_COMPATIBLE);
}
