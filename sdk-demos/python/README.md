# Demo tích hợp TinyASR bằng Python (`ctypes`)

Không cần cài bất kỳ thư viện ngoài nào (`ctypes` có sẵn trong Python).

## Windows & Linux
1. Đảm bảo đã build `tinyasr_sdk.dll` (Windows) hoặc `libtinyasr_sdk.so` (Linux) trong `rust/target/release/`.
2. Chạy:
```bash
python3 demo.py
# Hoặc nạp mô hình:
python3 demo.py path/to/vi.tzf path/to/silero_vad.onnx
```
