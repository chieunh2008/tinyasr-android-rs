"""Reusable Python ctypes wrapper & model manager for TinyASR SDK (Windows DLL / Linux SO)."""

import ctypes
import gzip
import json
import os
import shutil
import sys
import threading
import urllib.request
from typing import Callable, Optional

HUB_BASE = (
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/"
    "7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/"
)
VAD_FILE = "silero_vad.onnx"
PARA_FILE = "tinypar.tpar"

LANGUAGES = [
    {"code": "vi", "pack": "vi", "label": "Tiếng Việt (Vietnamese)"},
    {"code": "en", "pack": "en-ru-uk", "label": "English"},
    {"code": "zh-Hans", "pack": "zh", "label": "简体中文 (Chinese Simplified)"},
    {"code": "zh-Hant", "pack": "zh", "label": "繁體中文 (Chinese Traditional)"},
    {"code": "ja", "pack": "ja", "label": "日本語 (Japanese)"},
    {"code": "ko", "pack": "ko", "label": "한국어 (Korean)"},
    {"code": "fr", "pack": "fr-de", "label": "Français (French)"},
    {"code": "de", "pack": "fr-de", "label": "Deutsch (German)"},
    {"code": "es", "pack": "en-es-it-pt", "label": "Español (Spanish)"},
    {"code": "ru", "pack": "en-ru-uk", "label": "Русский (Russian)"},
    {"code": "th", "pack": "th-lo", "label": "ไทย (Thai)"},
    {"code": "id", "pack": "id-ms", "label": "Bahasa Indonesia"},
]

FILTER_PRESETS = [
    (1, "Speech (Khuyên dùng - lọc nhiễu + AGC)"),
    (2, "Noisy (Môi trường ồn)"),
    (0, "Off (Tắt lọc)"),
]


def default_models_dir() -> str:
    if getattr(sys, "frozen", False):
        d = os.path.join(os.path.dirname(sys.executable), "models")
    else:
        d = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".models"))
    os.makedirs(d, exist_ok=True)
    return d


def ensure_downloaded(
    models_dir: str,
    name: str,
    on_progress: Optional[Callable[[str, int], None]] = None,
) -> str:
    """Download <name>.gz from HuggingFace and decompress into models_dir/<name>."""
    os.makedirs(models_dir, exist_ok=True)
    target = os.path.join(models_dir, name)
    if os.path.exists(target) and os.path.getsize(target) > 1024:
        return target

    url = HUB_BASE + name + ".gz"
    tmp_gz = target + ".gz.part"
    tmp_out = target + ".part"

    if on_progress:
        on_progress(f"Đang tải {name}...", 0)

    try:
        req = urllib.request.Request(url, headers={"User-Agent": "TinyASR-Demo/1.0"})
        with urllib.request.urlopen(req, timeout=60) as resp, open(tmp_gz, "wb") as f_out:
            total = int(resp.headers.get("Content-Length") or 0)
            loaded = 0
            last_pct = -1
            while True:
                chunk = resp.read(65536)
                if not chunk:
                    break
                f_out.write(chunk)
                loaded += len(chunk)
                if total > 0 and on_progress:
                    pct = min(95, int(loaded * 95 / total))
                    if pct != last_pct:
                        last_pct = pct
                        mb_loaded = loaded / (1024 * 1024)
                        mb_total = total / (1024 * 1024)
                        on_progress(
                            f"Đang tải {name}... {pct}% ({mb_loaded:.1f}/{mb_total:.1f} MB)",
                            pct,
                        )

        if on_progress:
            on_progress(f"Đang giải nén {name}...", 97)

        with gzip.open(tmp_gz, "rb") as gz_in, open(tmp_out, "wb") as f_out:
            shutil.copyfileobj(gz_in, f_out, length=65536)

        os.replace(tmp_out, target)
        if on_progress:
            on_progress(f"Đã sẵn sàng {name}", 100)
        return target
    finally:
        for p in (tmp_gz, tmp_out):
            if os.path.exists(p):
                try:
                    os.remove(p)
                except OSError:
                    pass


def ensure_pack_models(
    models_dir: str,
    pack: str,
    on_progress: Optional[Callable[[str, int], None]] = None,
) -> tuple[str, str, str]:
    vad = ensure_downloaded(models_dir, VAD_FILE, on_progress)
    para = ensure_downloaded(models_dir, PARA_FILE, on_progress)
    asr = ensure_downloaded(models_dir, f"{pack}.tzf", on_progress)
    return asr, vad, para


class TinyAsrSdk:
    """Thread-safe high-level wrapper over tinyasr_sdk.dll / libtinyasr_sdk.so."""

    def __init__(self, lib_path: Optional[str] = None):
        self.lib = self._load_lib(lib_path)
        self._setup_signatures()
        self._lock = threading.Lock()
        self._models_ptr = None
        self._loaded_key: Optional[tuple[str, str, str]] = None
        self._session_ptr = None

    @staticmethod
    def _load_lib(explicit_path: Optional[str]) -> ctypes.CDLL:
        lib_name = "tinyasr_sdk.dll" if os.name == "nt" else "libtinyasr_sdk.so"
        base = os.path.abspath(os.path.join(os.path.dirname(__file__), "../../rust/target/release"))
        candidates = []
        if explicit_path:
            candidates.append(explicit_path)
        if getattr(sys, "frozen", False):
            candidates.append(os.path.join(os.path.dirname(sys.executable), lib_name))
            meipass = getattr(sys, "_MEIPASS", None)
            if meipass:
                candidates.append(os.path.join(meipass, lib_name))
        candidates.extend([
            os.path.join(base, lib_name),
            os.path.join(os.path.dirname(__file__), lib_name),
            os.path.join(os.getcwd(), lib_name),
            lib_name,
        ])
        for path in candidates:
            if os.path.exists(path):
                return ctypes.CDLL(path)
        raise FileNotFoundError(
            f"Không tìm thấy {lib_name}. Hãy build trước:\n"
            "  cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk --release"
        )

    def _setup_signatures(self):
        lib = self.lib
        lib.tinyasr_sdk_version.restype = ctypes.c_uint32
        lib.tinyasr_sdk_last_error.restype = ctypes.c_void_p
        lib.tinyasr_sdk_string_free.argtypes = [ctypes.c_void_p]

        lib.tinyasr_filter_new.argtypes = [ctypes.c_float, ctypes.c_int]
        lib.tinyasr_filter_new.restype = ctypes.c_void_p
        lib.tinyasr_filter_process.argtypes = [
            ctypes.c_void_p,
            ctypes.POINTER(ctypes.c_float),
            ctypes.c_size_t,
        ]
        lib.tinyasr_filter_free.argtypes = [ctypes.c_void_p]

        lib.tinyasr_sdk_load.argtypes = [
            ctypes.c_char_p,
            ctypes.c_char_p,
            ctypes.c_char_p,
            ctypes.c_int,
        ]
        lib.tinyasr_sdk_load.restype = ctypes.c_void_p
        lib.tinyasr_sdk_langs.argtypes = [ctypes.c_void_p]
        lib.tinyasr_sdk_langs.restype = ctypes.c_void_p
        lib.tinyasr_sdk_free.argtypes = [ctypes.c_void_p]

        lib.tinyasr_sdk_session_new.argtypes = [
            ctypes.c_void_p,
            ctypes.c_char_p,
            ctypes.c_int,
            ctypes.c_int,
            ctypes.c_int,
        ]
        lib.tinyasr_sdk_session_new.restype = ctypes.c_void_p
        lib.tinyasr_sdk_session_push.argtypes = [
            ctypes.c_void_p,
            ctypes.POINTER(ctypes.c_float),
            ctypes.c_size_t,
        ]
        lib.tinyasr_sdk_session_push.restype = ctypes.c_void_p
        lib.tinyasr_sdk_session_finish.argtypes = [ctypes.c_void_p]
        lib.tinyasr_sdk_session_finish.restype = ctypes.c_void_p
        lib.tinyasr_sdk_session_free.argtypes = [ctypes.c_void_p]

    def _read_and_free(self, ptr) -> str:
        if not ptr:
            return ""
        try:
            raw = ctypes.cast(ptr, ctypes.c_char_p).value
            return raw.decode("utf-8", errors="replace") if raw else ""
        finally:
            self.lib.tinyasr_sdk_string_free(ptr)

    def version(self) -> int:
        return int(self.lib.tinyasr_sdk_version())

    def last_error(self) -> str:
        return self._read_and_free(self.lib.tinyasr_sdk_last_error())

    def load_models(self, asr_path: str, vad_path: str, para_path: str = "", threads: int = 4) -> list[str]:
        key = (os.path.abspath(asr_path), os.path.abspath(vad_path), para_path)
        with self._lock:
            if self._models_ptr and self._loaded_key == key:
                langs = self._read_and_free(self.lib.tinyasr_sdk_langs(self._models_ptr))
                return [x for x in langs.split(",") if x]

            self._free_session_locked()
            if self._models_ptr:
                self.lib.tinyasr_sdk_free(self._models_ptr)
                self._models_ptr = None
                self._loaded_key = None

            ptr = self.lib.tinyasr_sdk_load(
                asr_path.encode("utf-8"),
                vad_path.encode("utf-8"),
                para_path.encode("utf-8") if para_path else b"",
                int(threads),
            )
            if not ptr:
                raise RuntimeError(self.last_error() or "Failed to load models")

            self._models_ptr = ptr
            self._loaded_key = key
            langs = self._read_and_free(self.lib.tinyasr_sdk_langs(ptr))
            return [x for x in langs.split(",") if x]

    def start_session(self, lang: str, filter_preset: int = 1, beam: int = 4, low_cpu: bool = False):
        with self._lock:
            if not self._models_ptr:
                raise RuntimeError("Models not loaded")
            self._free_session_locked()
            s_ptr = self.lib.tinyasr_sdk_session_new(
                self._models_ptr,
                lang.encode("utf-8"),
                int(beam),
                1 if low_cpu else 0,
                int(filter_preset),
            )
            if not s_ptr:
                raise RuntimeError(self.last_error() or f"Failed to create session for lang={lang}")
            self._session_ptr = s_ptr

    def push_pcm_bytes(self, raw_f32_le: bytes) -> list[dict]:
        n = len(raw_f32_le) // 4
        if n == 0:
            return []
        buf = (ctypes.c_float * n).from_buffer_copy(raw_f32_le[: n * 4])
        return self.push_pcm_array(buf, n)

    def push_pcm_array(self, float_array, n: int) -> list[dict]:
        with self._lock:
            if not self._session_ptr or n <= 0:
                return []
            ptr = self.lib.tinyasr_sdk_session_push(self._session_ptr, float_array, n)
            text = self._read_and_free(ptr)
        return json.loads(text) if text else []

    def finish_session(self) -> list[dict]:
        with self._lock:
            if not self._session_ptr:
                return []
            ptr = self.lib.tinyasr_sdk_session_finish(self._session_ptr)
            text = self._read_and_free(ptr)
            self._free_session_locked()
        return json.loads(text) if text else []

    def _free_session_locked(self):
        if self._session_ptr:
            self.lib.tinyasr_sdk_session_free(self._session_ptr)
            self._session_ptr = None

    def close(self):
        with self._lock:
            self._free_session_locked()
            if self._models_ptr:
                self.lib.tinyasr_sdk_free(self._models_ptr)
                self._models_ptr = None
                self._loaded_key = None


def append_words(base: str, words: list[dict]) -> str:
    out = base
    for w in words or []:
        text = w.get("text", "")
        if not text:
            continue
        join = bool(w.get("join", False))
        if not join and out and not out.endswith((" ", "\n")):
            out += " "
        out += text
    return out
