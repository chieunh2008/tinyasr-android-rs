"""Minimal Python ctypes demo for TinyASR SDK (Windows DLL / Linux SO)."""

import ctypes
import math
import os
import sys


def load_sdk():
    base = os.path.abspath(os.path.join(os.path.dirname(__file__), "../../rust/target/release"))
    lib_name = "tinyasr_sdk.dll" if os.name == "nt" else "libtinyasr_sdk.so"
    candidates = [
        os.path.join(base, lib_name),
        os.path.join(os.getcwd(), lib_name),
        lib_name,
    ]
    for path in candidates:
        if os.path.exists(path):
            return ctypes.CDLL(path)
    raise FileNotFoundError(f"Could not find {lib_name}. Build tinyasr-sdk first.")


def setup_signatures(lib):
    lib.tinyasr_sdk_version.restype = ctypes.c_uint32
    lib.tinyasr_sdk_last_error.restype = ctypes.c_void_p
    lib.tinyasr_sdk_string_free.argtypes = [ctypes.c_void_p]

    lib.tinyasr_filter_new.argtypes = [ctypes.c_float, ctypes.c_int]
    lib.tinyasr_filter_new.restype = ctypes.c_void_p
    lib.tinyasr_filter_process.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_float), ctypes.c_size_t]
    lib.tinyasr_filter_free.argtypes = [ctypes.c_void_p]

    lib.tinyasr_sdk_load.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_int]
    lib.tinyasr_sdk_load.restype = ctypes.c_void_p
    lib.tinyasr_sdk_langs.argtypes = [ctypes.c_void_p]
    lib.tinyasr_sdk_langs.restype = ctypes.c_void_p
    lib.tinyasr_sdk_free.argtypes = [ctypes.c_void_p]


def read_and_free(lib, ptr):
    if not ptr:
        return ""
    try:
        return ctypes.cast(ptr, ctypes.c_char_p).value.decode("utf-8")
    finally:
        lib.tinyasr_sdk_string_free(ptr)


def rms(buf):
    return math.sqrt(sum(x * x for x in buf) / len(buf))


def main():
    lib = load_sdk()
    setup_signatures(lib)

    print(f"[Python Demo] TinyASR SDK version: {lib.tinyasr_sdk_version()}")

    # 1. Demo input audio filter (DC offset + 20 Hz rumble)
    n = 8000
    arr_t = ctypes.c_float * n
    pcm = arr_t(*(0.30 + 0.20 * math.sin(2.0 * math.pi * 20.0 * i / 16000.0) for i in range(n)))
    before = rms(pcm[4000:])

    flt = lib.tinyasr_filter_new(16000.0, 1)  # 1 = TINYASR_FILTER_SPEECH
    lib.tinyasr_filter_process(flt, pcm, n)
    after = rms(pcm[4000:])
    lib.tinyasr_filter_free(flt)

    print(f"[Python Demo] Rumble+DC filter RMS: {before:.4f} -> {after:.4f}")

    # 2. Optional: pass <model.tzf> <silero_vad.onnx>
    if len(sys.argv) >= 3:
        m = lib.tinyasr_sdk_load(sys.argv[1].encode(), sys.argv[2].encode(), b"", 4)
        if not m:
            err = read_and_free(lib, lib.tinyasr_sdk_last_error())
            print(f"Load failed: {err}", file=sys.stderr)
            sys.exit(1)
        langs = read_and_free(lib, lib.tinyasr_sdk_langs(m))
        print(f"[Python Demo] Loaded model languages: {langs}")
        lib.tinyasr_sdk_free(m)
    else:
        print("[Python Demo] Pass <model.tzf> <silero_vad.onnx> to also test model loading.")


if __name__ == "__main__":
    main()
