"""TinyASR Python Realtime Web UI Demo (zero external Python dependencies).

Run:
    python3 demo.py
    python3 demo.py --port 8765
    python3 demo.py --cli              # Run quick CLI audio-filter check
"""

import argparse
import ctypes
import json
import math
import os
import sys
import threading
import webbrowser
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from sdk_wrapper import (
    LANGUAGES,
    TinyAsrSdk,
    default_models_dir,
    ensure_pack_models,
)

def resolve_web_ui_path() -> str:
    if getattr(sys, "frozen", False):
        meipass = getattr(sys, "_MEIPASS", os.path.dirname(sys.executable))
        bundled = os.path.join(meipass, "web-ui", "index.html")
        if os.path.exists(bundled):
            return bundled
        beside = os.path.join(os.path.dirname(sys.executable), "web-ui", "index.html")
        if os.path.exists(beside):
            return beside
    return os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "web-ui", "index.html"))


WEB_UI_PATH = resolve_web_ui_path()


def run_cli_check(sdk: TinyAsrSdk):
    print(f"[Python Demo] TinyASR SDK version: {sdk.version()}")
    n = 8000
    arr_t = ctypes.c_float * n
    pcm = arr_t(*(0.30 + 0.20 * math.sin(2.0 * math.pi * 20.0 * i / 16000.0) for i in range(n)))
    before = math.sqrt(sum(x * x for x in pcm[4000:]) / 4000)

    flt = sdk.lib.tinyasr_filter_new(16000.0, 1)
    sdk.lib.tinyasr_filter_process(flt, pcm, n)
    after = math.sqrt(sum(x * x for x in pcm[4000:]) / 4000)
    sdk.lib.tinyasr_filter_free(flt)
    print(f"[Python Demo] Rumble+DC filter RMS: {before:.4f} -> {after:.4f}")


class AppState:
    def __init__(self, sdk: TinyAsrSdk, models_dir: str, default_asr: str, default_vad: str):
        self.sdk = sdk
        self.models_dir = models_dir
        self.default_asr = default_asr
        self.default_vad = default_vad
        self.progress = {"active": False, "message": "", "percent": 0}
        self.progress_lock = threading.Lock()

    def set_progress(self, message: str, percent: int, active: bool = True):
        with self.progress_lock:
            self.progress = {"active": active, "message": message, "percent": percent}

    def get_progress(self) -> dict:
        with self.progress_lock:
            return dict(self.progress)


def make_handler(state: AppState):
    class DemoHandler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):
            # Keep terminal clean during realtime 160ms audio pushes
            if self.path != "/api/push" and self.path != "/api/progress":
                super().log_message(format, *args)

        def _send_json(self, payload: dict, status: int = HTTPStatus.OK):
            body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def _read_body(self) -> bytes:
            length = int(self.headers.get("Content-Length", "0") or 0)
            return self.rfile.read(length) if length > 0 else b""

        def do_GET(self):
            if self.path == "/" or self.path == "/index.html":
                try:
                    with open(WEB_UI_PATH, "rb") as f:
                        html = f.read()
                    self.send_response(HTTPStatus.OK)
                    self.send_header("Content-Type", "text/html; charset=utf-8")
                    self.send_header("Content-Length", str(len(html)))
                    self.end_headers()
                    self.wfile.write(html)
                except OSError as e:
                    self._send_json({"error": str(e)}, HTTPStatus.INTERNAL_SERVER_ERROR)
                return

            if self.path == "/api/info":
                self._send_json(
                    {
                        "backend": "Python (ctypes + http.server)",
                        "sdk_version": state.sdk.version(),
                        "models_dir": state.models_dir,
                        "languages": LANGUAGES,
                    }
                )
                return

            if self.path == "/api/progress":
                self._send_json(state.get_progress())
                return

            self._send_json({"error": "Not found"}, HTTPStatus.NOT_FOUND)

        def do_POST(self):
            if self.path == "/api/start":
                try:
                    data = json.loads(self._read_body().decode("utf-8") or "{}")
                    lang = data.get("lang") or "vi"
                    pack = data.get("pack") or "vi"
                    filter_preset = int(data.get("filter_preset", 1))
                    asr_path = (data.get("asr_path") or state.default_asr).strip()
                    vad_path = (data.get("vad_path") or state.default_vad).strip()
                    para_path = ""

                    if not asr_path or not vad_path:
                        asr_path, vad_path, para_path = ensure_pack_models(
                            state.models_dir,
                            pack,
                            on_progress=lambda msg, pct: state.set_progress(msg, pct, True),
                        )

                    state.set_progress("Đang nạp mô hình vào bộ nhớ...", 98, True)
                    langs = state.sdk.load_models(asr_path, vad_path, para_path)
                    # Fallback if custom model supports different lang code
                    chosen_lang = lang if (not langs or lang in langs) else langs[0]
                    state.sdk.start_session(chosen_lang, filter_preset=filter_preset)
                    state.set_progress("Đã sẵn sàng", 100, False)
                    self._send_json({"ok": True, "langs": langs, "lang": chosen_lang})
                except Exception as e:
                    state.set_progress(f"Lỗi: {e}", 0, False)
                    self._send_json({"ok": False, "error": str(e)}, HTTPStatus.BAD_REQUEST)
                return

            if self.path == "/api/push":
                try:
                    raw = self._read_body()
                    events = state.sdk.push_pcm_bytes(raw)
                    self._send_json({"events": events})
                except Exception as e:
                    self._send_json({"error": str(e)}, HTTPStatus.INTERNAL_SERVER_ERROR)
                return

            if self.path == "/api/stop":
                try:
                    events = state.sdk.finish_session()
                    self._send_json({"events": events})
                except Exception as e:
                    self._send_json({"error": str(e)}, HTTPStatus.INTERNAL_SERVER_ERROR)
                return

            self._send_json({"error": "Not found"}, HTTPStatus.NOT_FOUND)

    return DemoHandler


def main():
    parser = argparse.ArgumentParser(description="TinyASR Python Realtime Web UI Demo")
    parser.add_argument("--host", default="127.0.0.1", help="Host to bind (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=8765, help="Port to listen on (default: 8765)")
    parser.add_argument("--asr", default="", help="Optional local path to .tzf model")
    parser.add_argument("--vad", default="", help="Optional local path to silero_vad.onnx")
    parser.add_argument("--models-dir", default=default_models_dir(), help="Model cache directory")
    parser.add_argument("--no-browser", action="store_true", help="Do not auto-open browser")
    parser.add_argument("--cli", action="store_true", help="Run quick CLI filter test and exit")
    args = parser.parse_args()

    sdk = TinyAsrSdk()
    if args.cli:
        run_cli_check(sdk)
        return

    state = AppState(sdk, args.models_dir, args.asr, args.vad)
    server = ThreadingHTTPServer((args.host, args.port), make_handler(state))
    url = f"http://{args.host}:{args.port}"
    print(f"[TinyASR Python Web UI] SDK v{sdk.version()}")
    print(f"[TinyASR Python Web UI] Đang chạy tại: {url}")
    print("[TinyASR Python Web UI] Nhấn Ctrl+C để dừng.")

    if not args.no_browser:
        threading.Timer(0.5, lambda: webbrowser.open(url)).start()

    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nĐang dừng server...")
    finally:
        server.server_close()
        sdk.close()


if __name__ == "__main__":
    main()
