//! The caption at the bottom of the screen: a colored dot and the text recognized so far. It never takes focus or
//! clicks.

use std::ptr;

use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};

use wisp_lib::icons::TrayStatus;

const LINES: i32 = 2;
const BACKGROUND: COLORREF = 0x0026_201E;
const TEXT: COLORREF = 0x00F2_F0F0;

pub struct Overlay {
    pub hwnd: HWND,
    dpi: i32,
    font: HFONT,
    text: Vec<u16>,
    status: TrayStatus,
}

impl Overlay {
    pub fn new(class: *const u16, instance: HINSTANCE) -> Overlay {
        // SAFETY: `class` is a registered, null-terminated class name.
        let hwnd = unsafe {
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                class,
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            );
            SetLayeredWindowAttributes(h, 0, 236, LWA_ALPHA);
            let round = DWMWCP_ROUND; // Windows 11; ignored on 10
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, ptr::addr_of!(round).cast(), 4);
            h
        };
        Overlay { hwnd, dpi: 0, font: ptr::null_mut(), text: Vec::new(), status: TrayStatus::Idle }
    }

    fn px(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    /// Show on the monitor of the window being dictated into.
    pub fn show(&mut self, status: TrayStatus, text: &str) {
        // SAFETY: handles are checked by the calls; the structs are valid for them.
        unsafe {
            let mon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
            GetMonitorInfoW(mon, &mut mi);
            let (mut dx, mut dy) = (96, 96);
            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            if self.dpi != dx as i32 {
                self.dpi = dx as i32;
                if !self.font.is_null() {
                    DeleteObject(self.font);
                }
                // Nirmala UI has the Indian scripts; Segoe UI, for everything else, is its Latin twin
                let face: Vec<u16> = "Nirmala UI\0".encode_utf16().collect();
                self.font = CreateFontW(-self.px(17), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, u32::from(DEFAULT_CHARSET), 0, 0, u32::from(CLEARTYPE_QUALITY), 0, face.as_ptr());
            }
            let r = mi.rcWork;
            let w = self.px(620).min(r.right - r.left);
            let h = self.px(24 * LINES + 20);
            SetWindowPos(self.hwnd, HWND_TOPMOST, (r.left + r.right - w) / 2, r.bottom - h - self.px(40), w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.update(status, text);
    }

    pub fn update(&mut self, status: TrayStatus, text: &str) {
        self.status = status;
        self.text = text.encode_utf16().collect();
        // SAFETY: own window.
        unsafe { InvalidateRect(self.hwnd, ptr::null(), 0) };
    }

    pub fn set_status(&mut self, status: TrayStatus) {
        self.status = status;
        // SAFETY: own window.
        unsafe { InvalidateRect(self.hwnd, ptr::null(), 0) };
    }

    pub fn hide(&self) {
        // SAFETY: own window.
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    pub fn paint(&self) {
        // SAFETY: GDI objects are created, selected, restored and deleted in pairs; the text length is given.
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let screen = BeginPaint(self.hwnd, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut r);
            // off screen first, so that it does not flicker
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, r.right, r.bottom);
            let old_bmp = SelectObject(dc, bmp);
            let brush = CreateSolidBrush(BACKGROUND);
            FillRect(dc, &r, brush);
            DeleteObject(brush);

            let [red, green, blue, _] = self.status.color();
            let dot = CreateSolidBrush(u32::from(red) | u32::from(green) << 8 | u32::from(blue) << 16);
            let (old_brush, old_pen) = (SelectObject(dc, dot), SelectObject(dc, GetStockObject(NULL_PEN)));
            let (x, y, d) = (self.px(16), r.bottom / 2, self.px(5));
            Ellipse(dc, x, y - d, x + 2 * d, y + d);
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(dot);

            let old_font = SelectObject(dc, self.font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, TEXT);
            // the newest words: the text hangs from the bottom, and older lines are clipped off the top
            let area = RECT { left: self.px(40), top: self.px(10), right: r.right - self.px(16), bottom: r.bottom - self.px(10) };
            let mut fit = RECT { bottom: area.top, ..area };
            let flags = DT_WORDBREAK | DT_NOPREFIX;
            let len = self.text.len() as i32;
            if len > 0 {
                let h = DrawTextW(dc, self.text.as_ptr(), len, &mut fit, flags | DT_CALCRECT);
                let room = area.bottom - area.top;
                let top = if h > room { area.bottom - h } else { area.top + (room - h) / 2 };
                IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
                let mut at = RECT { top, bottom: top + h, ..area };
                DrawTextW(dc, self.text.as_ptr(), len, &mut at, flags);
            }
            SelectObject(dc, old_font);
            SelectClipRgn(dc, ptr::null_mut());
            BitBlt(screen, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(self.hwnd, &ps);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS},
        System::LibraryLoader::GetModuleHandleW,
        UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
    };

    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        DefWindowProcW(h, m, w, l)
    }

    /// Flashes the caption on screen: `cargo test --bins -- --ignored`. Never focused; its text is drawn. With
    /// WISP_CAPTION set, saves what was drawn there as raw 32-bit pixels.
    #[test]
    #[ignore = "shows a window"]
    fn caption() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class = windows_sys::w!("WispTest");
            let instance = GetModuleHandleW(ptr::null());
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, ..std::mem::zeroed() });
            let mut o = Overlay::new(class, instance);
            let long = "These older words have scrolled off the top because the caption only has room for two lines of text. ".repeat(3);
            o.show(TrayStatus::Recording, &format!("{long}नमस्ते, यह हिंदी है. The newest words."));
            assert_ne!(GetForegroundWindow(), o.hwnd);
            o.paint();
            DwmFlush();
            DwmFlush();
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(o.hwnd, &mut r);
            let screen = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, r.right, r.bottom);
            SelectObject(dc, bmp);
            assert_ne!(PrintWindow(o.hwnd, dc, 2 as PRINT_WINDOW_FLAGS), 0);
            let mut px = vec![0u8; (r.right * r.bottom * 4) as usize];
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: r.right, biHeight: -r.bottom, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            GetDIBits(dc, bmp, 0, r.bottom as u32, px.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
            o.hide();
            println!("{}x{}", r.right, r.bottom);
            if let Ok(p) = std::env::var("WISP_CAPTION") {
                std::fs::write(p, &px).unwrap();
            }
            assert!(px.chunks(4).filter(|p| p[..3].iter().all(|c| *c > 180)).count() > 200, "no text drawn");
        }
    }
}
