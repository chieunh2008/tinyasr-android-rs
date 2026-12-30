# TinyASR Android (Rust)

Ứng dụng Android (`.apk`) **tối giản, chỉ có chuyển giọng nói thành văn bản (Speech-to-Text)**, được viết bằng **Rust** dựa trên:
- [`mrfakename/tinyasr`](https://huggingface.co/spaces/mrfakename/tinyasr) (tham khảo UX và danh sách mô hình)
- [`dkaraush/tinyasr`](https://github.com/dkaraush/tinyasr) (thư viện nhận dạng giọng nói Rust thuần, không phụ thuộc bên ngoài, Apache-2.0)
- [`TelegramMessenger/TinyASR`](https://huggingface.co/TelegramMessenger/TinyASR) (các mô hình Zipformer INT4 ~30–38 MB mỗi gói ngôn ngữ, hỗ trợ hơn 70 ngôn ngữ bao gồm tiếng Việt)

## Tính năng chính
- **Chỉ chuyển giọng nói thành văn bản (STT)**: giao diện một màn hình gọn nhẹ, không có tính năng thừa.
- **Lõi xử lý 100% bằng Rust** (`libtinyasr_android.so` biên dịch cho `arm64-v8a` và `x86_64`).
- **Xử lý trực tiếp trên thiết bị (on-device)**: âm thanh từ micro không bao giờ rời khỏi điện thoại.
- **Tải mô hình 1 lần & lưu cache nội bộ**: tự động tải từ HuggingFace, giải nén `.gz` và lưu trong bộ nhớ ứng dụng.
- **Hỗ trợ đa ngôn ngữ**: mặc định **Tiếng Việt (`vi`)**, hỗ trợ tiếng Anh, Trung, Nhật, Hàn, Pháp, Đức, Tây Ban Nha, Nga, Thái, Indonesia, v.v.
- **Hiển thị trực tiếp (streaming)**: chữ tạm thời màu xanh khi đang nói, chữ chốt màu trắng khi dừng ngắt câu, hỗ trợ sao chép & xóa nhanh.

## Cấu trúc thư mục
```
tinyasr-android-rs/
├── rust/
│   ├── Cargo.toml                 # Cargo workspace (release LTO, strip)
│   ├── tinyasr-core/              # Lõi TinyASR bằng Rust thuần (từ dkaraush/tinyasr, Apache-2.0)
│   └── tinyasr-android/           # Cầu nối JNI (cdylib -> libtinyasr_android.so)
├── android/
│   └── src/main/
│       ├── AndroidManifest.xml
│       ├── java/com/tinyasr/stt/
│       │   ├── MainActivity.java  # Giao diện & luồng ghi âm AudioRecord 16 kHz
│       │   ├── ModelManager.java  # Tải, giải nén gzip & cache mô hình
│       │   └── NativeAsr.java     # Khai báo JNI gọi sang Rust
│       └── res/                   # Layout, strings, colors, drawables
└── build.sh                       # Script build Rust + đóng gói & ký APK
```

## Yêu cầu build
- Rust toolchain với target Android:
  ```bash
  rustup target add aarch64-linux-android x86_64-linux-android
  ```
- Android SDK (`platforms/android-35`, `build-tools/35.0.0`) & Android NDK (`28.2.13676358`)
- JDK 11+

## Build APK
```bash
chmod +x build.sh
./build.sh
```
File APK đầu ra nằm tại `build/tinyasr-stt.apk` (mặc định build cả `arm64-v8a` và `x86_64`).
Để chỉ build cho điện thoại ARM64:
```bash
ABIS="arm64-v8a" ./build.sh
```

## Chạy unit test phía host
```bash
cargo test --manifest-path rust/Cargo.toml
```

## Bản Windows (DLL SDK + CLI + Lọc âm thanh đầu vào + Demo đa ngôn ngữ)
- **`rust/tinyasr-sdk/`**: Thư viện Rust biên dịch ra `tinyasr_sdk.dll` (Windows) / `libtinyasr_sdk.so` (Linux) kèm header C [`tinyasr_sdk.h`](rust/tinyasr-sdk/include/tinyasr_sdk.h).
- **Bộ lọc âm thanh đầu vào** ([`rust/tinyasr-sdk/src/filter.rs`](rust/tinyasr-sdk/src/filter.rs)): khử DC offset, lọc thông cao (HPF), lọc thông thấp (LPF), noise gate mượt, AGC và soft limiter với 3 preset (`off`, `speech`, `noisy`) hoặc tuỳ chỉnh.
- **`rust/tinyasr-windows-cli/`**: CLI `tinyasr-stt.exe` đọc file WAV, lọc nhiễu (có thể xuất `--save-filtered`), chuyển giọng nói thành văn bản.
- **[`sdk-demos/`](sdk-demos/README.md)**: Hướng dẫn & demo đơn giản bằng **C**, **C# (.NET)**, **Python**, **Node.js**, **Go**, và **Rust**.
- **CI Windows**: [`.github/workflows/build-windows.yml`](.github/workflows/build-windows.yml) tự động build `tinyasr_sdk.dll` và `tinyasr-stt.exe` trên `windows-latest`.

## Giấy phép
- Mã nguồn `tinyasr-core` giữ nguyên giấy phép gốc **Apache-2.0** từ `dkaraush/tinyasr`.
- Các mô hình được tải trực tiếp khi người dùng sử dụng từ `TelegramMessenger/TinyASR` (Apache-2.0) và Silero VAD (MIT).
