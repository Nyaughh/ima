//! The tray icon is drawn in code: a ring with a dot while tracking, a ring
//! alone while paused. No image files, and it follows the taskbar's colour.

use std::ptr::null_mut;

use windows_sys::Win32::{
    Graphics::Gdi::{CreateBitmap, DeleteObject},
    System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
    UI::WindowsAndMessaging::{CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON},
};

use super::util::wide;

pub fn taskbar_is_light() -> bool {
    let mut value = 0u32;
    let mut size = 4u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide("SystemUsesLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    found == 0 && value == 1
}

/// How much of a pixel a shape covers, sampled 4x4 for smooth edges.
fn coverage(x: i32, y: i32, inside: impl Fn(f32, f32) -> bool) -> f32 {
    let mut hits = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            if inside(x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0) {
                hits += 1;
            }
        }
    }
    hits as f32 / 16.0
}

pub fn make(active: bool) -> HICON {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64);
    draw(size, active, if taskbar_is_light() { (0x1f, 0x23, 0x28) } else { (0xff, 0xff, 0xff) })
}

fn draw(size: i32, active: bool, (r, g, b): (u32, u32, u32)) -> HICON {

    let s = size as f32;
    let centre = s / 2.0;
    let outer = s * 0.44;
    let inner = outer - (s * 0.1).max(1.5);
    let dot = s * 0.17;
    let shape = |px: f32, py: f32| {
        let d = ((px - centre).powi(2) + (py - centre).powi(2)).sqrt();
        (d <= outer && d >= inner) || (active && d <= dot)
    };

    let mut pixels = vec![0u32; (size * size) as usize];
    for y in 0..size {
        for x in 0..size {
            let alpha = (coverage(x, y, shape) * 255.0).round() as u32;
            pixels[(y * size + x) as usize] = alpha << 24 | r << 16 | g << 8 | b;
        }
    }

    unsafe {
        let color = CreateBitmap(size, size, 1, 32, pixels.as_ptr().cast());
        // The mask is unused when the colour bitmap has alpha, but must exist.
        let mask_rows = vec![0u8; (((size + 15) / 16) * 2 * size) as usize];
        let mask = CreateBitmap(size, size, 1, 1, mask_rows.as_ptr().cast());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

#[cfg(test)]
mod tests {
    use std::ptr::null_mut;

    use windows_sys::Win32::{
        Graphics::Gdi::{CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS},
        UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL},
    };

    /// Lets Windows draw the icon onto a dark and a light taskbar colour, and
    /// returns the pixels it produced, top row first.
    fn composite(active: bool, ink: (u32, u32, u32), background: u32) -> Vec<u32> {
        const N: i32 = 32;
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: N, biHeight: -N, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = SelectObject(dc, bitmap);
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (N * N) as usize);
            pixels.fill(background);

            let icon = super::draw(N, active, ink);
            assert!(!icon.is_null(), "Windows refused the icon");
            assert_ne!(DrawIconEx(dc, 0, 0, icon, N, N, 0, null_mut(), DI_NORMAL), 0);
            let out = pixels.iter().map(|p| p & 0x00ff_ffff).collect();

            DestroyIcon(icon);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            out
        }
    }

    #[test]
    fn the_icon_is_a_ring_with_a_dot_only_while_tracking() {
        let at = |pixels: &[u32], x: usize, y: usize| pixels[y * 32 + x];
        let dark = 0x0020_2020;

        let tracking = composite(true, (0xff, 0xff, 0xff), dark);
        assert_eq!(at(&tracking, 16, 16), 0x00ff_ffff, "the dot in the middle");
        assert_eq!(at(&tracking, 16, 3), 0x00ff_ffff, "the ring at the top");
        assert_eq!(at(&tracking, 16, 9), dark, "the gap between ring and dot");
        assert_eq!(at(&tracking, 0, 0), dark, "the corner is see-through");

        let paused = composite(false, (0xff, 0xff, 0xff), dark);
        assert_eq!(at(&paused, 16, 16), dark, "no dot while paused");
        assert_eq!(at(&paused, 16, 3), 0x00ff_ffff);

        // On a light taskbar the ink is dark and edges blend, never halo.
        let light = composite(true, (0x1f, 0x23, 0x28), 0x00f3_f3f3);
        assert_eq!(at(&light, 16, 16), 0x001f_2328);
        assert!(light.iter().all(|p| (p & 0xff) <= 0xf3), "nothing brighter than the background");
    }
}
