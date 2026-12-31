# Demo TinyASR bằng Python (Web UI & Desktop Tkinter)

Thư mục này có **2 bản demo giao diện trực quan** hỗ trợ ghi âm micro và hiển thị kết quả chuyển giọng nói thành văn bản **realtime** (tự động tải mô hình từ HuggingFace nếu chưa có, hoặc chọn file cục bộ):

## 1. Web UI (`demo.py`) — Không cần cài thư viện ngoài
Dùng sẵn `ctypes` + `http.server` của Python và micro từ trình duyệt.

```bash
python3 demo.py
# Tuỳ chọn:
# python3 demo.py --port 8765 --asr path/to/vi.tzf --vad path/to/silero_vad.onnx
# python3 demo.py --cli   # Chạy test nhanh bộ lọc âm thanh trên terminal
```
Trình duyệt sẽ tự mở tại `http://127.0.0.1:8765`.

## 2. Desktop UI (`desktop_demo.py`) — Cửa sổ Tkinter
Giao diện cửa sổ desktop gốc dùng `tkinter`, thu âm micro trực tiếp qua `sounddevice`:

```bash
pip install sounddevice
python3 desktop_demo.py
```

## Yêu cầu
- Đã build `tinyasr_sdk.dll` (Windows) hoặc `libtinyasr_sdk.so` (Linux) trong `rust/target/release/`:
  ```bash
  cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk --release
  ```
