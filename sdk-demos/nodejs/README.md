# Demo TinyASR bằng Node.js (`koffi` + Web UI Realtime)

Giao diện Web trực quan giúp ghi âm trực tiếp từ micro trình duyệt và trả kết quả chuyển giọng nói thành văn bản **realtime** (tự động tải mô hình từ HuggingFace nếu chưa có).

## Cài đặt & chạy (Windows & Linux)
1. Build `tinyasr_sdk.dll` (Windows) hoặc `libtinyasr_sdk.so` (Linux):
   ```bash
   cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk --release
   ```
2. Cài đặt và chạy:
   ```bash
   npm install
   node demo.mjs
   ```
   Trình duyệt sẽ tự mở tại `http://127.0.0.1:8766`.

## Tuỳ chọn dòng lệnh
```bash
node demo.mjs --port 8766 --no-browser
node demo.mjs --asr path/to/vi.tzf --vad path/to/silero_vad.onnx
node demo.mjs --cli    # Chạy test nhanh bộ lọc âm thanh trên terminal
```
