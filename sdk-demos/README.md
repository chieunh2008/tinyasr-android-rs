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

Hoặc chạy 1 lệnh trên Windows để build cả SDK + **file chạy `.exe` cho toàn bộ app demo** vào thư mục `dist/`:
```powershell
.\sdk-demos\build-demos.ps1
# Đầu ra trong dist/:
#   dist/csharp-desktop/TinyAsrDemo.exe
#   dist/python-web/tinyasr-python-web.exe
#   dist/python-desktop/tinyasr-python-desktop.exe
#   dist/nodejs-web/start-demo.bat
#   dist/sdk/tinyasr_sdk.dll & tinyasr-stt.exe
```

Hoặc tải bản build sẵn từ GitHub Actions workflow [`.github/workflows/build-windows.yml`](../.github/workflows/build-windows.yml) (artifact `tinyasr-windows-x64`).

## Bộ lọc âm thanh đầu vào (Audio Filter)
Mọi ngôn ngữ đều có thể dùng trực tiếp 3 preset hoặc cấu hình tuỳ chỉnh:

| Preset | Giá trị | Pipeline DSP |
|---|---|---|
| `TINYASR_FILTER_OFF` | `0` | Bỏ qua lọc (pass-through) |
| `TINYASR_FILTER_SPEECH` | `1` | Khử DC + HPF 80 Hz + LPF 7500 Hz + Noise Gate `-48 dB` + AGC + soft limiter |
| `TINYASR_FILTER_NOISY` | `2` | Khử DC + HPF 120 Hz + LPF 7000 Hz + Noise Gate `-38 dB` + AGC + soft limiter |

## Danh sách demo & hướng dẫn từng ngôn ngữ

| Ngôn ngữ | Thư mục | Giao diện & cách kết nối |
|---|---|---|
| **Python (Web UI + Desktop Tkinter)** | [`python/`](python/) | `ctypes.CDLL` — **Web UI realtime** (`demo.py`, không cần cài thư viện ngoài) & **Desktop Tkinter** (`desktop_demo.py`, thu âm micro qua `sounddevice`) |
| **Node.js (Web UI)** | [`nodejs/`](nodejs/) | `koffi` FFI — **Web UI realtime** (`demo.mjs`, thu âm micro trình duyệt, tự tải model) |
| **C# (.NET 8 WinForms)** | [`csharp/`](csharp/) | `DllImport("tinyasr_sdk")` — **Windows Desktop UI realtime** (thu âm micro qua `winmm.dll`, không cần gói NuGet ngoài) |
| **C** | [`c/`](c/) | Liên kết trực tiếp `tinyasr_sdk.h` + `tinyasr_sdk.dll` / `.so` (CLI) |
| **Go** | [`go/`](go/) | `cgo` (hoặc `syscall.NewLazyDLL` trên Windows) (CLI) |
| **Rust** | [`rust/`](rust/) | Phụ thuộc trực tiếp crate `tinyasr-sdk` (CLI) |

> **Web UI dùng chung**: [`web-ui/index.html`](web-ui/index.html) được dùng bởi cả Python Web UI và Node.js Web UI, hỗ trợ ghi âm micro 16 kHz, thanh đo âm lượng trực tiếp, chọn ngôn ngữ, bộ lọc âm thanh và hiển thị chữ tạm thời + chữ chốt realtime.

## Quy ước bộ nhớ chung
- Mọi chuỗi `char*` do SDK trả về (`tinyasr_sdk_last_error`, `tinyasr_sdk_langs`, `tinyasr_sdk_session_push`, `tinyasr_sdk_session_finish`, `tinyasr_sdk_file_next`, `tinyasr_sdk_lid_detect`) **phải được giải phóng** bằng `tinyasr_sdk_string_free(ptr)`.
- Định dạng âm thanh cho STT: **16 kHz, mono, float32 trong khoảng `[-1.0, 1.0]`**.
- Tải mô hình `.tzf.gz`, `silero_vad.onnx.gz`, `tinypar.tpar.gz` (giải nén `.gz` trước khi nạp) từ:
  `https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models`
