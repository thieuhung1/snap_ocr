use std::time::Instant;

use image::{RgbaImage, imageops::FilterType};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::HSTRING,
};

/// A Windows OCR language pack installed on the current machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrLanguage {
    pub tag: String,
    pub display_name: String,
}

/// Result of running OCR on an image.
#[derive(Clone, Debug)]
pub struct OcrOutput {
    pub text: String,
    pub line_count: usize,
    pub elapsed_ms: u128,
}

/// List all OCR languages currently installed in Windows.
pub fn list_available_languages() -> Vec<OcrLanguage> {
    let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };

    langs
        .into_iter()
        .filter_map(|lang| {
            let tag = lang.LanguageTag().ok()?.to_string_lossy();
            let display_name = lang
                .DisplayName()
                .ok()
                .map(|s| s.to_string_lossy())
                .unwrap_or_else(|| tag.clone());
            Some(OcrLanguage { tag, display_name })
        })
        .collect()
}

/// Pick the preferred default language: Vietnamese (`vi*`) if installed, else `en-US`, else first available.
pub fn pick_default_language(langs: &[OcrLanguage]) -> Option<String> {
    if let Some(vi) = langs
        .iter()
        .find(|l| l.tag.to_ascii_lowercase().starts_with("vi"))
    {
        return Some(vi.tag.clone());
    }
    if let Some(en) = langs.iter().find(|l| l.tag.eq_ignore_ascii_case("en-US")) {
        return Some(en.tag.clone());
    }
    langs.first().map(|l| l.tag.clone())
}

/// Check whether a Vietnamese Windows OCR language pack is installed.
pub fn has_vietnamese_pack(langs: &[OcrLanguage]) -> bool {
    langs
        .iter()
        .any(|l| l.tag.to_ascii_lowercase().starts_with("vi"))
}

/// Convert RGBA8 pixel buffer to BGRA8 pixel buffer expected by Windows `OcrEngine`.
pub fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        bgra.push(px[2]); // B
        bgra.push(px[1]); // G
        bgra.push(px[0]); // R
        bgra.push(px[3]); // A
    }
    bgra
}

/// Resize image if it exceeds Windows OCR `max_dim`, or upscale tiny crops for better accuracy.
pub fn prepare_image_for_ocr(
    width: u32,
    height: u32,
    rgba: &[u8],
    max_dim: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if width == 0 || height == 0 {
        return Err("Ảnh đầu vào có kích thước bằng 0.".to_string());
    }

    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Kích thước ảnh vượt quá giới hạn bộ nhớ.".to_string())?;

    if rgba.len() != expected_len {
        return Err("Dữ liệu pixel ảnh không khớp với kích thước.".to_string());
    }

    let safe_max = max_dim.max(256);

    // Downscale if larger than Windows OCR MaxImageDimension
    if width > safe_max || height > safe_max {
        let img = RgbaImage::from_raw(width, height, rgba.to_vec())
            .ok_or_else(|| "Không thể tạo bộ đệm ảnh để thu nhỏ.".to_string())?;
        let scale = (safe_max as f64 / width as f64).min(safe_max as f64 / height as f64);
        let new_w = ((width as f64 * scale).round() as u32).clamp(1, safe_max);
        let new_h = ((height as f64 * scale).round() as u32).clamp(1, safe_max);
        let resized = image::imageops::resize(&img, new_w, new_h, FilterType::Lanczos3);
        return Ok((new_w, new_h, resized.into_raw()));
    }

    // Gently upscale very small text crops (e.g. single line snips < 48px tall)
    if height < 48 && width.saturating_mul(2) <= safe_max && height.saturating_mul(2) <= safe_max {
        let img = RgbaImage::from_raw(width, height, rgba.to_vec())
            .ok_or_else(|| "Không thể tạo bộ đệm ảnh để phóng to.".to_string())?;
        let new_w = width * 2;
        let new_h = height * 2;
        let resized = image::imageops::resize(&img, new_w, new_h, FilterType::CatmullRom);
        return Ok((new_w, new_h, resized.into_raw()));
    }

    Ok((width, height, rgba.to_vec()))
}

/// Run Windows Built-in OCR on an RGBA8 image buffer.
pub fn recognize_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    lang_tag: Option<&str>,
) -> Result<OcrOutput, String> {
    let started = Instant::now();

    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600);
    let (prep_w, prep_h, prep_rgba) = prepare_image_for_ocr(width, height, rgba, max_dim)?;
    let bgra = rgba_to_bgra(&prep_rgba);

    let engine = create_ocr_engine(lang_tag)?;

    let writer = DataWriter::new().map_err(|e| format!("Lỗi khởi tạo DataWriter: {e}"))?;
    writer
        .WriteBytes(&bgra)
        .map_err(|e| format!("Lỗi ghi dữ liệu ảnh vào buffer: {e}"))?;
    let buffer = writer
        .DetachBuffer()
        .map_err(|e| format!("Lỗi tạo IBuffer cho ảnh: {e}"))?;

    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        prep_w as i32,
        prep_h as i32,
    )
    .map_err(|e| format!("Lỗi tạo SoftwareBitmap: {e}"))?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("Lỗi gọi RecognizeAsync: {e}"))?
        .get()
        .map_err(|e| format!("Lỗi trong quá trình nhận diện chữ: {e}"))?;

    let lines_view = result
        .Lines()
        .map_err(|e| format!("Không thể đọc danh sách dòng OCR: {e}"))?;

    let mut lines = Vec::new();
    for line in lines_view {
        if let Ok(line_text) = line.Text() {
            let trimmed = line_text.to_string_lossy().trim().to_string();
            if !trimmed.is_empty() {
                lines.push(trimmed);
            }
        }
    }

    let line_count = lines.len();
    let text = lines.join("\n");

    Ok(OcrOutput {
        text,
        line_count,
        elapsed_ms: started.elapsed().as_millis(),
    })
}

fn create_ocr_engine(lang_tag: Option<&str>) -> Result<OcrEngine, String> {
    if let Some(tag) = lang_tag {
        let h_tag = HSTRING::from(tag);
        let lang = Language::CreateLanguage(&h_tag)
            .map_err(|e| format!("Ngôn ngữ OCR '{tag}' không hợp lệ: {e}"))?;
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
            return Ok(engine);
        }
    }

    OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
        format!("Không thể khởi tạo Windows OCR Engine (hãy kiểm tra gói ngôn ngữ Windows): {e}")
    })
}

/// Collapse line breaks into single spaces — useful when copying multi-line paragraphs.
pub fn collapse_lines(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_to_bgra() {
        let rgba = vec![10, 20, 30, 255, 200, 100, 50, 128];
        let bgra = rgba_to_bgra(&rgba);
        assert_eq!(bgra, vec![30, 20, 10, 255, 50, 100, 200, 128]);
    }

    #[test]
    fn test_prepare_image_downscales_oversized() {
        let w = 1000;
        let h = 500;
        let rgba = vec![255u8; (w * h * 4) as usize];
        let (nw, nh, out) = prepare_image_for_ocr(w, h, &rgba, 500).unwrap();
        assert_eq!(nw, 500);
        assert_eq!(nh, 250);
        assert_eq!(out.len(), (nw * nh * 4) as usize);
    }

    #[test]
    fn test_prepare_image_upscales_tiny_crop() {
        let w = 120;
        let h = 24;
        let rgba = vec![255u8; (w * h * 4) as usize];
        let (nw, nh, out) = prepare_image_for_ocr(w, h, &rgba, 2600).unwrap();
        assert_eq!(nw, 240);
        assert_eq!(nh, 48);
        assert_eq!(out.len(), (nw * nh * 4) as usize);
    }

    #[test]
    fn test_pick_default_language_prefers_vietnamese() {
        let langs = vec![
            OcrLanguage {
                tag: "en-US".into(),
                display_name: "English (US)".into(),
            },
            OcrLanguage {
                tag: "vi-VN".into(),
                display_name: "Vietnamese".into(),
            },
        ];
        assert_eq!(pick_default_language(&langs).as_deref(), Some("vi-VN"));
        assert!(has_vietnamese_pack(&langs));
    }

    #[test]
    fn test_collapse_lines() {
        let input = "Xin chào\n  thế giới\r\n   Rust OCR!  ";
        assert_eq!(collapse_lines(input), "Xin chào thế giới Rust OCR!");
    }

    #[test]
    fn test_windows_ocr_live_smoke() {
        let langs = list_available_languages();
        assert!(
            !langs.is_empty(),
            "Expected at least one Windows OCR language pack installed"
        );

        // Blank white 120x60 RGBA image should run through Windows OCR without error
        let rgba = vec![255u8; 120 * 60 * 4];
        let lang = pick_default_language(&langs);
        let output =
            recognize_rgba(120, 60, &rgba, lang.as_deref()).expect("Windows OCR smoke test failed");
        assert_eq!(output.text, "");
        assert_eq!(output.line_count, 0);
    }
}
