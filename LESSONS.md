# Lessons Learned (`snap_ocr`)

- [x1] Khi tạo dự án Rust mới trên máy Windows đang dùng toolchain mặc định `stable-x86_64-pc-windows-gnu` đi kèm LLVM-MinGW → luôn kiểm tra `.cargo/config.toml` của các dự án hiện có và cấu hình `[target.x86_64-pc-windows-gnu] linker = "rust-lld"` ngay từ đầu để tránh lỗi linker `unable to find library -lgcc_eh / -lgcc` → kiểm tra: `cargo test` link và pass ngay ở lần build đầu tiên.
- [x1] Khi ẩn cửa sổ `eframe`/`winit` bằng `ViewportCommand::Visible(false)` trước tác vụ nền → luồng nền phải tự gọi lại `send_viewport_cmd(ViewportCommand::Visible(true))` trước `request_repaint()` để đánh thức event loop → kiểm tra: bấm Chụp màn hình, overlay luôn hiện lại.
- [x1] Khi dùng `egui` drag để chọn vùng kèm chuột phải để hủy → chỉ nhận drag từ `PointerButton::Primary` và hủy ngay ở `pointer.secondary_pressed()` → kiểm tra: bấm chuột phải hơi di nhẹ tay vẫn hủy ngay.
- [x1] Khi tác vụ nền lọc kết quả bằng `active_job_id` → mọi hành động Xóa/Reset phải tăng `active_job_id` và tắt cờ loading → kiểm tra: bấm Xóa giữa chừng không bị kết quả cũ ghi đè lại UI/Clipboard.
