# Demo tích hợp TinyASR bằng C

## Windows (MSVC Developer Command Prompt)
```powershell
cl demo.c /I..\..\rust\tinyasr-sdk\include ..\..\rust\target\release\tinyasr_sdk.dll.lib /Fe:demo.exe
copy ..\..\rust\target\release\tinyasr_sdk.dll .
.\demo.exe
```

## Linux (GCC)
```bash
gcc demo.c -I../../rust/tinyasr-sdk/include -L../../rust/target/release -ltinyasr_sdk -Wl,-rpath,../../rust/target/release -lm -o demo
./demo
```
