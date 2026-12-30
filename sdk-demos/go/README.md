# Demo tích hợp TinyASR bằng Go (`cgo`)

## Linux
```bash
go run main.go
# Hoặc nạp mô hình:
go run main.go path/to/vi.tzf path/to/silero_vad.onnx
```

## Windows
Cần cài MinGW-w64 (`gcc`) cho `cgo` và đặt `tinyasr_sdk.dll` cạnh file thực thi:
```powershell
set CGO_ENABLED=1
go build -o demo.exe main.go
copy ..\..\rust\target\release\tinyasr_sdk.dll .
.\demo.exe
```
*(Gợi ý: nếu không muốn dùng `cgo` trên Windows, có thể gọi thẳng `tinyasr_sdk.dll` bằng `syscall.NewLazyDLL("tinyasr_sdk.dll")`.)*
