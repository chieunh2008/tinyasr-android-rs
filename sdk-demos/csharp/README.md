# Demo tích hợp TinyASR bằng C# (.NET P/Invoke)

## Windows
1. Copy `tinyasr_sdk.dll` (từ `rust\target\release\tinyasr_sdk.dll`) vào cùng thư mục với `TinyAsrDemo.csproj`.
2. Chạy:
```powershell
dotnet run
```

## Linux
```bash
LD_LIBRARY_PATH=../../rust/target/release dotnet run
```
*(Nếu dùng .NET 9/10 trở lên, có thể đổi `<TargetFramework>` trong `.csproj` thành phiên bản .NET đã cài trên máy.)*
