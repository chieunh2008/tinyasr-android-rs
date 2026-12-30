# Demo tích hợp TinyASR bằng Rust (native crate)

Dùng trực tiếp crate `tinyasr-sdk` mà không cần đi qua C ABI / DLL.

## Windows & Linux
```bash
cargo run --release
# Hoặc nạp mô hình:
cargo run --release -- path/to/vi.tzf path/to/silero_vad.onnx
```
