//! Only ask the selected window to paint its own client area. Never fall
//! back to a desktop DC, even for applications without PrintWindow support.
use super::{validate, Target};
use image::{codecs::jpeg::JpegEncoder, imageops::thumbnail, Rgb, RgbImage};
use std::{ptr::null_mut, sync::atomic::AtomicBool};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    Storage::Xps::{PrintWindow, PW_CLIENTONLY},
    UI::WindowsAndMessaging::{GetClientRect, GetWindowDisplayAffinity, PW_RENDERFULLCONTENT, WDA_NONE},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Frame {
    origin: [i32; 2],
    size: [u32; 2],
    pub(super) width: u32,
    pub(super) height: u32,
}

impl Frame {
    pub(super) fn get(hwnd: HWND) -> Result<Self, String> {
        let mut origin = POINT::default();
        let mut rect = RECT::default();
        // SAFETY: local structs are live for both synchronous calls.
        if unsafe { GetClientRect(hwnd, &mut rect) == 0 || ClientToScreen(hwnd, &mut origin) == 0 } || rect.right <= 0 || rect.bottom <= 0 {
            return Err("无法读取窗口客户区，请先还原窗口。".into());
        }
        let size = [rect.right as u32, rect.bottom as u32];
        let longest = size[0].max(size[1]).max(1280) as u64;
        let scale = |x| ((u64::from(x) * 1280 / longest) as u32).max(1);
        Ok(Self {
            origin: [origin.x, origin.y],
            size,
            width: scale(size[0]),
            height: scale(size[1]),
        })
    }

    pub(super) fn relative(&self, rect: windows::Win32::Foundation::RECT) -> Option<[i32; 4]> {
        let axis = |x: i32, index: usize, extent: u32| {
            let n = self.size[index];
            let offset = x.saturating_sub(self.origin[index]).clamp(0, n as i32) as i64;
            (offset * i64::from(extent) / i64::from(n)) as i32
        };
        let left = axis(rect.left, 0, self.width);
        let top = axis(rect.top, 1, self.height);
        let right = axis(rect.right, 0, self.width);
        let bottom = axis(rect.bottom, 1, self.height);
        (left < right && top < bottom).then_some([left, top, right, bottom])
    }

    pub(super) fn jpeg(&self, target: &Target, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
        let [w, h] = self.size;
        if w > 8192 || h > 8192 || w * h > 16_777_216 {
            return Err("窗口过大，请缩小后再预览。".into());
        }
        let hwnd = validate(target, cancel)?;
        let mut affinity = 0;
        // SAFETY: this is a fresh 32-bit top-down, private DIB. Neither the
        // caller nor another thread holds a reference to its bytes. Flush GDI
        // before reading and detach it before deleting the bitmap and DC.
        let pixels = unsafe {
            if GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity != WDA_NONE {
                return Err("该窗口禁止截图。".into());
            }
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err("无法创建窗口预览。".into());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return Err("无法创建窗口位图。".into());
            }
            let old = SelectObject(dc, bitmap);
            let data = (|| {
                if old.is_null() || bits.is_null() {
                    return Err("无法获取窗口位图。".to_owned());
                }
                let len = (w * h * 4) as usize;
                bits.cast::<u8>().write_bytes(0, len);
                validate(target, cancel)?;
                if PrintWindow(hwnd, dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT) == 0 || GdiFlush() == 0 {
                    return Err("应用未返回窗口图像。".into());
                }
                if Self::get(validate(target, cancel)?)? != *self {
                    return Err("窗口位置或大小已改变，请重新预览。".into());
                }
                let buf = std::slice::from_raw_parts(bits.cast::<u8>(), len);
                if buf.chunks_exact(4).all(|p| p[..3] == buf[..3]) {
                    return Err("该窗口返回了空白图像，请改用控件列表。".into());
                }
                Ok(RgbImage::from_fn(w, h, |x, y| {
                    let i = ((y * w + x) * 4) as usize;
                    Rgb([buf[i + 2], buf[i + 1], buf[i]])
                }))
            })();
            if !old.is_null() {
                SelectObject(dc, old);
            }
            DeleteDC(dc);
            DeleteObject(bitmap);
            data?
        };
        let scaled = if w > self.width || h > self.height { thumbnail(&pixels, self.width, self.height) } else { pixels };
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 85).encode_image(&scaled).map_err(|_| "无法编码窗口预览。")?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err("窗口图像超过 2 MiB，请缩小窗口。".into());
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_rect_is_clipped_and_scaled_for_negative_monitor_origin() {
        let frame = Frame {
            origin: [-2500, -300],
            size: [2560, 1920],
            width: 1280,
            height: 960,
        };
        let mut r = windows::Win32::Foundation::RECT {
            left: -3000,
            top: -100,
            right: -1300,
            bottom: 2200,
        };
        assert_eq!(frame.relative(r), Some([0, 100, 600, 960]));
        r.right = -2500;
        assert_eq!(frame.relative(r), None);
    }
}
