# Demo TinyASR bằng C# (.NET 8 WinForms Desktop UI)

Ứng dụng Windows Desktop trực quan (không cần cài thêm gói NuGet ngoài):
- Ghi âm trực tiếp từ micro Windows (16 kHz mono) qua `winmm.dll` tích hợp sẵn.
- Tự động tìm `tinyasr_sdk.dll` trong `rust\target\release\` hoặc cùng thư mục chạy.
- Tự động tải mô hình theo ngôn ngữ từ HuggingFace (hoặc chọn file `.tzf` / `silero_vad.onnx` cục bộ).
- Hiển thị âm lượng micro và kết quả nhận dạng **realtime** (chữ tạm thời màu xanh, chữ chốt màu trắng).

## Chạy trên Windows
1. Build `tinyasr_sdk.dll`:
   ```powershell
   cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk --release
   ```
2. Chạy ứng dụng WinForms:
   ```powershell
   cd sdk-demos\csharp
   dotnet run
   ```
*(Nếu dùng .NET 9/10 trở lên, có thể đổi `<TargetFramework>` trong `TinyAsrDemo.csproj` thành `net9.0-windows` hoặc `net10.0-windows`.)*
