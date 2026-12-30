# Hướng dẫn tích hợp TinyASR SDK (Windows & Linux)

Thư viện `rust/tinyasr-sdk` biên dịch lõi **Rust** của TinyASR + bộ **lọc âm thanh đầu vào (Audio Filter)** thành thư viện động chuẩn C ABI:
- **Windows**: `tinyasr_sdk.dll` (kèm `tinyasr_sdk.dll.lib` hoặc `libtinyasr_sdk.dll.a`)
- **Linux**: `libtinyasr_sdk.so`
- **Header C**: [`rust/tinyasr-sdk/include/tinyasr_sdk.h`](../rust/tinyasr-sdk/include/tinyasr_sdk.h)

## Build thư viện gốc (Rust)

Trên **Windows** (MSVC):
```powershell
cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk -p tinyasr-windows-cli --release
# Đầu ra:
#   rust/target/release/tinyasr_sdk.dll
#   rust/target/release/tinyasr_sdk.dll.lib
#   rust/target/release/tinyasr-stt.exe
```

Trên **Linux**:
```bash
cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk -p tinyasr-windows-cli --release
# Đầu ra:
#   rust/target/release/libtinyasr_sdk.so
#   rust/target/release/tinyasr-stt
```

Hoặc dùng GitHub Actions workflow `.github/workflows/build-windows.yml` để tự động build bản Windows `.dll` + `.exe` trên runner `windows-latest`.

## Bộ lọc âm thanh đầu vào (Audio Filter)
Mọi ngôn ngữ đều có thể dùng trực tiếp 3 preset hoặc cấu hình tuỳ chỉnh:

| Preset | Giá trị | Pipeline DSP |
|---|---|---|
| `TINYASR_FILTER_OFF` | `0` | Bỏ qua lọc (pass-through) |
| `TINYASR_FILTER_SPEECH` | `1` | Khử DC + HPF 80 Hz + LPF 7500 Hz + Noise Gate `-48 dB` + AGC + soft limiter |
| `TINYASR_FILTER_NOISY` | `2` | Khử DC + HPF 120 Hz + LPF 7000 Hz + Noise Gate `-38 dB` + AGC + soft limiter |

## Danh sách demo & hướng dẫn từng ngôn ngữ

| Ngôn ngữ | Thư mục | Cách kết nối |
|---|---|---|
| **C** | [`c/`](c/) | Liên kết trực tiếp `tinyasr_sdk.h` + `tinyasr_sdk.dll` / `.so` |
| **C# (.NET)** | [`csharp/`](csharp/) | `DllImport("tinyasr_sdk")` (P/Invoke) |
| **Python** | [`python/`](python/) | `ctypes.CDLL` (không cần cài thêm thư viện) |
| **Node.js / JS** | [`nodejs/`](nodejs/) | `koffi` FFI (gọi trực tiếp DLL/SO) |
| **Go** | [`go/`](go/) | `cgo` (hoặc `syscall.NewLazyDLL` trên Windows) |
| **Rust** | [`rust/`](rust/) | Phụ thuộc trực tiếp crate `tinyasr-sdk` |

## Quy ước bộ nhớ chung
- Mọi chuỗi `char*` do SDK trả về (`tinyasr_sdk_last_error`, `tinyasr_sdk_langs`, `tinyasr_sdk_session_push`, `tinyasr_sdk_session_finish`, `tinyasr_sdk_file_next`, `tinyasr_sdk_lid_detect`) **phải được giải phóng** bằng `tinyasr_sdk_string_free(ptr)`.
- Định dạng âm thanh cho STT: **16 kHz, mono, float32 trong khoảng `[-1.0, 1.0]`**.
- Tải mô hình `.tzf.gz`, `silero_vad.onnx.gz`, `tinypar.tpar.gz` (giải nén `.gz` trước khi nạp) từ:
  `https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models`
