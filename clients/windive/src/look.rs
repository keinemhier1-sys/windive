//! Windive's icon, drawn in code: a blue drop with a white arrow diving
//! down into a wave. No icon file, no resource compiler in the build; the
//! pixels are OS-neutral and tested, only `icon()` talks to Windows.

/// BGRA pixels (premultiplied alpha), `size` x `size`, row 0 at the top.
pub fn pixels(size: u32) -> Vec<u8> {
    const SS: u32 = 4; // samples per axis, for smooth edges
    let mut out = vec![0u8; (size * size * 4) as usize];
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    // Normalised coordinates, -1..1, y down.
                    let x = ((px * SS + sx) as f32 + 0.5) / (size * SS) as f32 * 2.0 - 1.0;
                    let y = ((py * SS + sy) as f32 + 0.5) / (size * SS) as f32 * 2.0 - 1.0;
                    if let Some((cr, cg, cb)) = sample(x, y) {
                        r += cr;
                        g += cg;
                        b += cb;
                        a += 1.0;
                    }
                }
            }
            let n = (SS * SS) as f32;
            let i = ((py * size + px) * 4) as usize;
            // Premultiplied: colour sums are already weighted by coverage.
            out[i] = (b / n * 255.0) as u8;
            out[i + 1] = (g / n * 255.0) as u8;
            out[i + 2] = (r / n * 255.0) as u8;
            out[i + 3] = (a / n * 255.0) as u8;
        }
    }
    out
}

/// The colour at one point, None outside the icon.
fn sample(x: f32, y: f32) -> Option<(f32, f32, f32)> {
    if x * x + y * y > 0.96 {
        return None;
    }
    // White arrow: a shaft and a head, pointing down.
    let shaft = x.abs() < 0.16 && (-0.62..0.12).contains(&y);
    let head = (0.0..0.52).contains(&y) && x.abs() < 0.46 - (y - 0.0) * 0.88;
    let head = head && y > 0.0;
    // A wave the arrow dives into.
    let wave_y = 0.62 + 0.07 * (x * 7.0).sin();
    let wave = (y - wave_y).abs() < 0.07 && x.abs() < 0.8;
    if shaft || head || wave {
        return Some((1.0, 1.0, 1.0));
    }
    // Blue, lighter at the top.
    let t = (y + 1.0) / 2.0;
    Some((0.23 - 0.12 * t, 0.51 - 0.28 * t, 0.96 - 0.4 * t))
}

#[cfg(windows)]
pub fn icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, IDI_APPLICATION, LoadIconW, SM_CXSMICON,
    };
    // SAFETY: a DIB section sized for `size` x `size` BGRA pixels, filled
    // through the pointer Windows returns, then turned into an icon; the
    // bitmaps are deleted once the icon holds its own copies.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16) as u32;
        let px = pixels(size);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let fallback = || LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        let Ok(color) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return fallback();
        };
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        };
        let icon: HICON = CreateIconIndirect(&ii).unwrap_or_else(|_| fallback());
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_with_a_white_arrow_and_clear_corners() {
        let s = 32;
        let p = pixels(s);
        let at = |x: u32, y: u32| {
            let i = ((y * s + x) * 4) as usize;
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        };
        assert_eq!(at(0, 0)[3], 0, "corners are transparent");
        assert_eq!(at(16, 10), [255, 255, 255, 255], "the shaft is white");
        let side = at(5, 16);
        assert_eq!(side[3], 255);
        assert!(side[0] > side[2], "the body is blue (B over R)");
    }
}
