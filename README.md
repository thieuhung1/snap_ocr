# Snap OCR — Copy chữ trong ảnh (Rust)

Ứng dụng desktop Windows gọn nhẹ viết bằng **Rust (`eframe`/`egui` + Windows OCR WinRT)** giúp trích xuất và copy chữ từ ảnh nhanh chóng, chạy hoàn toàn offline.

## Tính năng
- **Chụp vùng màn hình (`Ctrl+Shift+S`)**: Khoanh vùng trực tiếp trên màn hình để lấy chữ.
- **Dán ảnh từ Clipboard (`Ctrl+V`)**: Hỗ trợ dán ngay ảnh vừa chụp bằng `Win+Shift+S` hoặc copy từ trình duyệt.
- **Kéo-thả hoặc Mở file ảnh**: Hỗ trợ `PNG`, `JPG`, `JPEG`, `BMP`, `WEBP`.
- **Tự động copy vào Clipboard**: Nhận diện xong là có thể dán (`Ctrl+V`) ngay vào Word/Zalo/Browser.
- **Nối 1 dòng**: Gộp các dòng bị ngắt thành một đoạn văn liền mạch.
- **Không cần cài thêm phần mềm ngoài**: Dùng trực tiếp `Windows.Media.Ocr.OcrEngine` tích hợp sẵn của Windows.

## Cài gói OCR Tiếng Việt (nếu Windows chưa có)
Nếu trong danh sách ngôn ngữ của app chưa thấy `Vietnamese (vi-VN)`, mở **PowerShell (Run as Administrator)** và chạy:

```powershell
Add-WindowsCapability -Online -Name Language.OCR~~~vi-VN~0.0.1.0
```

Sau đó bấm nút **Tải lại** ngay trên thanh công cụ của app.

## Build & Chạy

```powershell
cargo test
cargo build --release
.\target\release\snap_ocr.exe
```
