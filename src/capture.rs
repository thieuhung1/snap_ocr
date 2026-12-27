use std::mem::size_of;

use windows::Win32::{
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    },
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
};

use crate::clipboard::LoadedImage;

/// Capture the entire primary monitor as an RGBA8 image using Win32 GDI `BitBlt`.
pub fn capture_primary_screen() -> Result<LoadedImage, String> {
    unsafe {
        let width = GetSystemMetrics(SM_CXSCREEN);
        let height = GetSystemMetrics(SM_CYSCREEN);
        if width <= 0 || height <= 0 {
            return Err("Không thể lấy kích thước màn hình chính.".to_string());
        }

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("Không thể lấy Device Context của màn hình.".to_string());
        }

        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return Err("Không thể tạo CompatibleDC.".to_string());
        }

        let hbitmap = CreateCompatibleBitmap(screen_dc, width, height);
        if hbitmap.is_invalid() {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return Err("Không thể tạo CompatibleBitmap.".to_string());
        }

        let old_obj = SelectObject(mem_dc, hbitmap);
        let blit_res = BitBlt(mem_dc, 0, 0, width, height, screen_dc, 0, 0, SRCCOPY);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // negative height -> top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        let scanlines = if blit_res.is_ok() {
            GetDIBits(
                mem_dc,
                hbitmap,
                0,
                height as u32,
                Some(bgra.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbitmap);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);

        if blit_res.is_err() || scanlines == 0 {
            return Err("Chụp màn hình thất bại (BitBlt/GetDIBits).".to_string());
        }

        // Convert BGRA -> opaque RGBA8 (GDI leaves the alpha byte as 0)
        let mut rgba = Vec::with_capacity(bgra.len());
        for px in bgra.as_chunks::<4>().0 {
            rgba.push(px[2]); // R
            rgba.push(px[1]); // G
            rgba.push(px[0]); // B
            rgba.push(255); // A
        }

        Ok(LoadedImage::new(
            width as u32,
            height as u32,
            rgba,
            "Chụp màn hình",
        ))
    }
}

/// Crop a rectangular region defined by two arbitrary corners (in pixel coordinates).
/// Handles inverted drags (right-to-left / bottom-to-top) and clamps safely to image bounds.
pub fn crop_rgba_by_corners(
    img: &LoadedImage,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) -> Result<LoadedImage, String> {
    let min_x = x0.min(x1).floor().clamp(0.0, img.width as f32) as u32;
    let min_y = y0.min(y1).floor().clamp(0.0, img.height as f32) as u32;
    let max_x = x0.max(x1).ceil().clamp(0.0, img.width as f32) as u32;
    let max_y = y0.max(y1).ceil().clamp(0.0, img.height as f32) as u32;

    let crop_w = max_x.saturating_sub(min_x);
    let crop_h = max_y.saturating_sub(min_y);

    if crop_w < 4 || crop_h < 4 {
        return Err("Vùng chọn quá nhỏ. Hãy kéo một vùng lớn hơn để nhận diện chữ.".to_string());
    }

    let mut out = Vec::with_capacity((crop_w as usize) * (crop_h as usize) * 4);
    let stride = (img.width as usize) * 4;
    let row_bytes = (crop_w as usize) * 4;

    for row in min_y..max_y {
        let start = (row as usize) * stride + (min_x as usize) * 4;
        out.extend_from_slice(&img.rgba[start..start + row_bytes]);
    }

    Ok(LoadedImage::new(crop_w, crop_h, out, "Vùng chụp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crop_handles_inverted_drag_and_clamping() {
        // 10x10 image where each pixel R = x, G = y, B = 0, A = 255
        let mut rgba = Vec::with_capacity(10 * 10 * 4);
        for y in 0..10u8 {
            for x in 0..10u8 {
                rgba.extend_from_slice(&[x, y, 0, 255]);
            }
        }
        let img = LoadedImage::new(10, 10, rgba, "test");

        // Drag from (8, 7) to (2, 3) -> x in 2..8 (w=6), y in 3..7 (h=4)
        let cropped = crop_rgba_by_corners(&img, 8.0, 7.0, 2.0, 3.0).unwrap();
        assert_eq!(cropped.width, 6);
        assert_eq!(cropped.height, 4);
        // Top-left pixel of crop should be (2, 3)
        assert_eq!(&cropped.rgba[0..4], &[2, 3, 0, 255]);
        // Bottom-right pixel of crop should be (7, 6)
        let last = cropped.rgba.len() - 4;
        assert_eq!(&cropped.rgba[last..], &[7, 6, 0, 255]);
    }

    #[test]
    fn test_crop_rejects_tiny_selection() {
        let img = LoadedImage::new(20, 20, vec![255; 20 * 20 * 4], "test");
        assert!(crop_rgba_by_corners(&img, 5.0, 5.0, 7.0, 7.0).is_err());
    }
}
