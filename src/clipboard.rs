use std::path::Path;

use arboard::Clipboard;

/// Decoded RGBA8 image ready for preview and OCR.
#[derive(Clone, Debug)]
pub struct LoadedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub source_label: String,
}

impl LoadedImage {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>, source_label: impl Into<String>) -> Self {
        Self {
            width,
            height,
            rgba,
            source_label: source_label.into(),
        }
    }
}

/// Read an image from the Windows clipboard and return it as RGBA8.
pub fn read_image_from_clipboard() -> Result<LoadedImage, String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("Không thể mở Clipboard: {e}"))?;
    let img = clipboard.get_image().map_err(|_| {
        "Clipboard hiện không có ảnh. Hãy chụp ảnh hoặc copy ảnh trước rồi nhấn Ctrl+V.".to_string()
    })?;

    let width = u32::try_from(img.width)
        .map_err(|_| "Kích thước ảnh trong Clipboard không hợp lệ".to_string())?;
    let height = u32::try_from(img.height)
        .map_err(|_| "Kích thước ảnh trong Clipboard không hợp lệ".to_string())?;

    if width == 0 || height == 0 {
        return Err("Ảnh trong Clipboard bị rỗng.".to_string());
    }

    Ok(LoadedImage::new(
        width,
        height,
        img.bytes.into_owned(),
        "Clipboard",
    ))
}

/// Copy recognized text into the system clipboard.
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("Không thể mở Clipboard: {e}"))?;
    clipboard
        .set_text(text.to_owned())
        .map_err(|e| format!("Không thể copy vào Clipboard: {e}"))
}

/// Load an image file (PNG, JPEG, BMP, WEBP) from disk into RGBA8.
pub fn load_image_from_path(path: &Path) -> Result<LoadedImage, String> {
    let dyn_img = image::open(path)
        .map_err(|e| format!("Không thể đọc file ảnh '{}': {e}", path.display()))?;
    let rgba_img = dyn_img.to_rgba8();
    let (width, height) = rgba_img.dimensions();
    let label = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());

    Ok(LoadedImage::new(width, height, rgba_img.into_raw(), label))
}
