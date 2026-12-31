"""TinyASR Python Desktop UI Demo (Tkinter + sounddevice).

Install microphone dependency:
    pip install sounddevice

Run:
    python3 desktop_demo.py
"""

import ctypes
import math
import queue
import threading
import time
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

from sdk_wrapper import (
    FILTER_PRESETS,
    LANGUAGES,
    TinyAsrSdk,
    append_words,
    default_models_dir,
    ensure_pack_models,
)

try:
    import sounddevice as sd
except ImportError:
    sd = None

SAMPLE_RATE = 16000
CHUNK_FRAMES = 2560  # 160ms @ 16kHz


class TinyAsrDesktopApp:
    def __init__(self, root: tk.Tk):
        self.root = root
        self.root.title("TinyASR Realtime Desktop Demo (Python Tkinter)")
        self.root.geometry("760x620")
        self.root.minsize(620, 520)
        self.root.configure(bg="#0f172a")

        self.sdk = TinyAsrSdk()
        self.models_dir = default_models_dir()

        self.committed_text = ""
        self.partial_text = ""
        self.is_recording = False
        self.is_busy = False
        self.stop_event = threading.Event()
        self.audio_queue: queue.Queue[bytes] = queue.Queue()
        self.stream = None
        self.worker_thread = None
        self.start_time = 0.0

        self._build_ui()
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)

    def _build_ui(self):
        bg = "#0f172a"
        card = "#1e293b"
        fg = "#f8fafc"
        muted = "#94a3b8"
        accent = "#38bdf8"

        style = ttk.Style()
        try:
            style.theme_use("clam")
        except tk.TclError:
            pass
        style.configure("TCombobox", fieldbackground="#0b1220", background="#1e293b", foreground=fg)
        style.configure("Horizontal.TProgressbar", troughcolor="#0b1220", background="#3b82f6")

        container = tk.Frame(self.root, bg=bg, padx=18, pady=16)
        container.pack(fill=tk.BOTH, expand=True)

        # Header
        header = tk.Frame(container, bg=bg)
        header.pack(fill=tk.X)
        tk.Label(
            header,
            text="TinyASR Realtime Demo",
            bg=bg,
            fg=fg,
            font=("Segoe UI", 18, "bold"),
        ).pack(side=tk.LEFT)
        tk.Label(
            header,
            text=f"Python Tkinter • SDK v{self.sdk.version()}",
            bg=bg,
            fg=muted,
            font=("Segoe UI", 10),
        ).pack(side=tk.RIGHT, pady=(6, 0))

        # Controls Card
        ctrl = tk.Frame(container, bg=card, padx=14, pady=12, highlightbackground="#334155", highlightthickness=1)
        ctrl.pack(fill=tk.X, pady=(12, 10))

        row1 = tk.Frame(ctrl, bg=card)
        row1.pack(fill=tk.X)

        tk.Label(row1, text="Ngôn ngữ:", bg=card, fg=muted, font=("Segoe UI", 10)).pack(side=tk.LEFT)
        self.lang_var = tk.StringVar(value=LANGUAGES[0]["label"])
        self.lang_combo = ttk.Combobox(
            row1,
            textvariable=self.lang_var,
            values=[x["label"] for x in LANGUAGES],
            state="readonly",
            width=28,
        )
        self.lang_combo.pack(side=tk.LEFT, padx=(8, 16))

        tk.Label(row1, text="Bộ lọc:", bg=card, fg=muted, font=("Segoe UI", 10)).pack(side=tk.LEFT)
        self.filter_var = tk.StringVar(value=FILTER_PRESETS[0][1])
        self.filter_combo = ttk.Combobox(
            row1,
            textvariable=self.filter_var,
            values=[label for _, label in FILTER_PRESETS],
            state="readonly",
            width=30,
        )
        self.filter_combo.pack(side=tk.LEFT, padx=(8, 0), fill=tk.X, expand=True)

        # Microphone input device selector
        row_mic = tk.Frame(ctrl, bg=card)
        row_mic.pack(fill=tk.X, pady=(10, 0))
        tk.Label(row_mic, text="Micro đầu vào:", bg=card, fg=muted, font=("Segoe UI", 10)).pack(side=tk.LEFT)
        self.mic_devices: list[tuple[int | None, str]] = []
        self.mic_var = tk.StringVar(value="Mặc định hệ thống")
        self.mic_combo = ttk.Combobox(row_mic, textvariable=self.mic_var, state="readonly")
        self.mic_combo.pack(side=tk.LEFT, padx=(8, 6), fill=tk.X, expand=True)
        self.refresh_mic_btn = tk.Button(
            row_mic,
            text="↻",
            command=self._refresh_mics,
            bg="#334155",
            fg=fg,
            relief=tk.FLAT,
            padx=8,
            cursor="hand2",
        )
        self.refresh_mic_btn.pack(side=tk.LEFT)
        self._refresh_mics()

        # Optional local model paths
        row2 = tk.Frame(ctrl, bg=card)
        row2.pack(fill=tk.X, pady=(10, 0))
        tk.Label(row2, text="Model cục bộ (tuỳ chọn):", bg=card, fg=muted, font=("Segoe UI", 9)).pack(side=tk.LEFT)
        self.asr_path_var = tk.StringVar(value="")
        self.vad_path_var = tk.StringVar(value="")
        tk.Entry(row2, textvariable=self.asr_path_var, bg="#0b1220", fg=fg, insertbackground=fg, relief=tk.FLAT, width=22).pack(side=tk.LEFT, padx=(6, 4))
        tk.Button(row2, text="Chọn .tzf", command=self._browse_asr, bg="#334155", fg=fg, relief=tk.FLAT, padx=8).pack(side=tk.LEFT, padx=(0, 8))
        tk.Entry(row2, textvariable=self.vad_path_var, bg="#0b1220", fg=fg, insertbackground=fg, relief=tk.FLAT, width=22).pack(side=tk.LEFT, padx=(0, 4))
        tk.Button(row2, text="Chọn VAD", command=self._browse_vad, bg="#334155", fg=fg, relief=tk.FLAT, padx=8).pack(side=tk.LEFT)

        # Status + Progress
        self.status_var = tk.StringVar(value="Sẵn sàng. Nhấn 'Bắt đầu ghi âm' (tự tải model nếu để trống).")
        self.status_label = tk.Label(ctrl, textvariable=self.status_var, bg=card, fg=accent, font=("Segoe UI", 10), anchor="w")
        self.status_label.pack(fill=tk.X, pady=(10, 0))

        self.progress = ttk.Progressbar(ctrl, mode="determinate", maximum=100)
        self.progress.pack(fill=tk.X, pady=(6, 0))
        self.progress.pack_forget()

        # Audio Level Meter Card
        meter_card = tk.Frame(container, bg=card, padx=14, pady=10, highlightbackground="#334155", highlightthickness=1)
        meter_card.pack(fill=tk.X, pady=(0, 10))
        tk.Label(meter_card, text="Âm lượng mic:", bg=card, fg=muted, font=("Segoe UI", 10)).pack(side=tk.LEFT)
        self.meter_canvas = tk.Canvas(meter_card, height=12, bg="#0b1220", highlightthickness=0)
        self.meter_canvas.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(10, 12))
        self.meter_bar = self.meter_canvas.create_rectangle(0, 0, 0, 12, fill="#22c55e", width=0)
        self.timer_var = tk.StringVar(value="00:00")
        tk.Label(meter_card, textvariable=self.timer_var, bg=card, fg=fg, font=("Consolas", 11, "bold")).pack(side=tk.RIGHT)

        # Transcript Box
        text_card = tk.Frame(container, bg=card, padx=2, pady=2, highlightbackground="#334155", highlightthickness=1)
        text_card.pack(fill=tk.BOTH, expand=True, pady=(0, 12))

        scrollbar = tk.Scrollbar(text_card)
        scrollbar.pack(side=tk.RIGHT, fill=tk.Y)

        self.transcript_box = tk.Text(
            text_card,
            bg="#0b1220",
            fg=fg,
            font=("Segoe UI", 13),
            wrap=tk.WORD,
            padx=14,
            pady=12,
            relief=tk.FLAT,
            yscrollcommand=scrollbar.set,
            state=tk.DISABLED,
        )
        self.transcript_box.pack(fill=tk.BOTH, expand=True)
        scrollbar.config(command=self.transcript_box.yview)

        self.transcript_box.tag_configure("committed", foreground="#f8fafc")
        self.transcript_box.tag_configure("partial", foreground="#38bdf8", font=("Segoe UI", 13, "italic"))
        self.transcript_box.tag_configure("placeholder", foreground="#64748b", font=("Segoe UI", 12, "italic"))
        self._render_transcript()

        # Action Buttons
        actions = tk.Frame(container, bg=bg)
        actions.pack(fill=tk.X)

        self.record_btn = tk.Button(
            actions,
            text="🎙️  Bắt đầu ghi âm",
            command=self._toggle_recording,
            bg="#3b82f6",
            fg="#ffffff",
            activebackground="#2563eb",
            activeforeground="#ffffff",
            font=("Segoe UI", 12, "bold"),
            relief=tk.FLAT,
            height=2,
            cursor="hand2",
        )
        self.record_btn.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 10))

        self.copy_btn = tk.Button(
            actions,
            text="Sao chép",
            command=self._copy_text,
            bg="#1e293b",
            fg=fg,
            activebackground="#334155",
            activeforeground=fg,
            font=("Segoe UI", 11),
            relief=tk.FLAT,
            width=12,
            height=2,
            cursor="hand2",
        )
        self.copy_btn.pack(side=tk.LEFT, padx=(0, 10))

        self.clear_btn = tk.Button(
            actions,
            text="Xoá",
            command=self._clear_text,
            bg="#1e293b",
            fg=muted,
            activebackground="#334155",
            activeforeground=fg,
            font=("Segoe UI", 11),
            relief=tk.FLAT,
            width=10,
            height=2,
            cursor="hand2",
        )
        self.clear_btn.pack(side=tk.LEFT)

    def _browse_asr(self):
        path = filedialog.askopenfilename(title="Chọn file model ASR (.tzf)", filetypes=[("TinyASR model", "*.tzf"), ("All files", "*.*")])
        if path:
            self.asr_path_var.set(path)

    def _browse_vad(self):
        path = filedialog.askopenfilename(title="Chọn file VAD (silero_vad.onnx)", filetypes=[("ONNX model", "*.onnx"), ("All files", "*.*")])
        if path:
            self.vad_path_var.set(path)

    def _refresh_mics(self):
        prev_label = self.mic_var.get()
        items: list[tuple[int | None, str]] = [(None, "Mặc định hệ thống")]
        if sd is not None:
            try:
                for idx, dev in enumerate(sd.query_devices()):
                    if dev.get("max_input_channels", 0) > 0:
                        items.append((idx, f"[{idx}] {dev['name']}"))
            except Exception:
                pass
        self.mic_devices = items
        labels = [label for _, label in items]
        self.mic_combo["values"] = labels
        if prev_label in labels:
            self.mic_var.set(prev_label)
        else:
            self.mic_combo.current(0)

    def _set_status(self, text: str, color: str = "#38bdf8"):
        self.root.after(0, lambda: (self.status_var.set(text), self.status_label.config(fg=color)))

    def _set_progress(self, pct: int | None):
        def _upd():
            if pct is None:
                self.progress.pack_forget()
            else:
                if not self.progress.winfo_ismapped():
                    self.progress.pack(fill=tk.X, pady=(6, 0))
                self.progress["value"] = max(0, min(100, pct))

        self.root.after(0, _upd)

    def _update_meter(self, rms: float):
        def _upd():
            w = max(1, self.meter_canvas.winfo_width())
            fill_w = min(w, int(w * min(1.0, rms * 4.5)))
            color = "#22c55e" if rms < 0.15 else ("#f59e0b" if rms < 0.3 else "#ef4444")
            self.meter_canvas.coords(self.meter_bar, 0, 0, fill_w, 12)
            self.meter_canvas.itemconfig(self.meter_bar, fill=color)

        self.root.after(0, _upd)

    def _tick_timer(self):
        if not self.is_recording:
            return
        sec = int(time.time() - self.start_time)
        self.timer_var.set(f"{sec // 60:02d}:{sec % 60:02d}")
        self.root.after(500, self._tick_timer)

    def _apply_events(self, events: list[dict]):
        changed = False
        for ev in events:
            t = ev.get("type")
            if t == "commit":
                self.committed_text = append_words(self.committed_text, ev.get("words", []))
                self.partial_text = ""
                changed = True
            elif t == "replace":
                self.committed_text = append_words("", ev.get("words", []))
                self.partial_text = ""
                changed = True
            elif t == "partial":
                pb = append_words("", ev.get("open", []))
                pb = append_words(pb, ev.get("tail", []))
                self.partial_text = pb
                changed = True
        if changed:
            self.root.after(0, self._render_transcript)

    def _render_transcript(self):
        self.transcript_box.config(state=tk.NORMAL)
        self.transcript_box.delete("1.0", tk.END)
        if not self.committed_text and not self.partial_text:
            self.transcript_box.insert(tk.END, "Nội dung giọng nói sẽ hiển thị tại đây theo thời gian thực...", "placeholder")
        else:
            if self.committed_text:
                self.transcript_box.insert(tk.END, self.committed_text, "committed")
            if self.partial_text:
                if self.committed_text and not self.committed_text.endswith((" ", "\n")):
                    self.transcript_box.insert(tk.END, " ", "committed")
                self.transcript_box.insert(tk.END, self.partial_text, "partial")
        self.transcript_box.see(tk.END)
        self.transcript_box.config(state=tk.DISABLED)

    def _toggle_recording(self):
        if self.is_recording:
            self._stop_recording()
        else:
            self._start_recording()

    def _start_recording(self):
        if self.is_busy:
            return
        if sd is None:
            messagebox.showerror(
                "Thiếu thư viện sounddevice",
                "Để ghi âm từ micro trong Python Desktop UI, hãy cài đặt:\n\n    pip install sounddevice",
            )
            return

        self.is_busy = True
        self.stop_event.clear()
        self.record_btn.config(state=tk.DISABLED, text="Đang chuẩn bị...")
        self.lang_combo.config(state=tk.DISABLED)
        self.filter_combo.config(state=tk.DISABLED)
        self.mic_combo.config(state=tk.DISABLED)
        self.refresh_mic_btn.config(state=tk.DISABLED)

        lang_idx = max(0, self.lang_combo.current())
        lang_entry = LANGUAGES[lang_idx]
        filter_idx = max(0, self.filter_combo.current())
        filter_preset = FILTER_PRESETS[filter_idx][0]
        mic_idx = max(0, self.mic_combo.current())
        selected_mic_device = self.mic_devices[mic_idx][0] if mic_idx < len(self.mic_devices) else None
        asr_custom = self.asr_path_var.get().strip()
        vad_custom = self.vad_path_var.get().strip()

        def worker():
            try:
                para_path = ""
                if asr_custom and vad_custom:
                    asr_path, vad_path = asr_custom, vad_custom
                else:
                    asr_path, vad_path, para_path = ensure_pack_models(
                        self.models_dir,
                        lang_entry["pack"],
                        on_progress=lambda msg, pct: (self._set_status(msg), self._set_progress(pct)),
                    )

                self._set_status("Đang nạp mô hình vào bộ nhớ...")
                self._set_progress(98)
                langs = self.sdk.load_models(asr_path, vad_path, para_path)
                chosen_lang = lang_entry["code"] if (not langs or lang_entry["code"] in langs) else langs[0]
                self.sdk.start_session(chosen_lang, filter_preset=filter_preset)
                self._set_progress(None)

                # Clear stale audio queue
                while not self.audio_queue.empty():
                    try:
                        self.audio_queue.get_nowait()
                    except queue.Empty:
                        break

                def audio_callback(indata, frames, time_info, status):
                    if self.stop_event.is_set():
                        return
                    self.audio_queue.put(bytes(indata))

                self.stream = sd.RawInputStream(
                    device=selected_mic_device,
                    samplerate=SAMPLE_RATE,
                    channels=1,
                    dtype="float32",
                    blocksize=CHUNK_FRAMES,
                    callback=audio_callback,
                )
                self.stream.start()
                self.is_recording = True
                self.start_time = time.time()

                self.root.after(0, self._on_recording_started, lang_entry["label"])

                while not self.stop_event.is_set():
                    try:
                        raw = self.audio_queue.get(timeout=0.1)
                    except queue.Empty:
                        continue
                    n = len(raw) // 4
                    if n == 0:
                        continue
                    buf = (ctypes.c_float * n).from_buffer_copy(raw[: n * 4])
                    # Compute RMS for visual meter
                    rms = math.sqrt(sum(buf[i] * buf[i] for i in range(0, n, 4)) / max(1, n // 4))
                    self._update_meter(rms)
                    events = self.sdk.push_pcm_array(buf, n)
                    if events:
                        self._apply_events(events)

                # Drain remaining chunks & finish session
                events = self.sdk.finish_session()
                if events:
                    self._apply_events(events)

            except Exception as e:
                self._set_status(f"Lỗi: {e}", "#ef4444")
                self._set_progress(None)
            finally:
                if self.stream is not None:
                    try:
                        self.stream.stop()
                        self.stream.close()
                    except Exception:
                        pass
                    self.stream = None
                self.is_recording = False
                self.is_busy = False
                self.partial_text = ""
                self._update_meter(0.0)
                self.root.after(0, self._on_recording_stopped)

        self.worker_thread = threading.Thread(target=worker, daemon=True)
        self.worker_thread.start()

    def _on_recording_started(self, lang_label: str):
        self.record_btn.config(state=tk.NORMAL, text="⏹️  Dừng ghi âm", bg="#ef4444", activebackground="#dc2626")
        self._set_status(f"Đang lắng nghe ({lang_label})... Hãy nói vào micro.", "#22c55e")
        self._tick_timer()

    def _on_recording_stopped(self):
        self._render_transcript()
        self.record_btn.config(state=tk.NORMAL, text="🎙️  Bắt đầu ghi âm", bg="#3b82f6", activebackground="#2563eb")
        self.lang_combo.config(state="readonly")
        self.filter_combo.config(state="readonly")
        self.mic_combo.config(state="readonly")
        self.refresh_mic_btn.config(state=tk.NORMAL)
        if not self.status_var.get().startswith("Lỗi:"):
            self._set_status("Đã dừng ghi âm. Nhấn nút để ghi âm tiếp.", "#38bdf8")

    def _stop_recording(self):
        self.stop_event.set()
        self.record_btn.config(state=tk.DISABLED, text="Đang chốt kết quả...")

    def _copy_text(self):
        text = self.committed_text.strip()
        if not text:
            return
        self.root.clipboard_clear()
        self.root.clipboard_append(text)
        self._set_status("Đã sao chép văn bản vào clipboard ✓", "#22c55e")

    def _clear_text(self):
        self.committed_text = ""
        self.partial_text = ""
        self.timer_var.set("00:00")
        self._render_transcript()

    def _on_close(self):
        self.stop_event.set()
        self.sdk.close()
        self.root.destroy()


def main():
    root = tk.Tk()
    TinyAsrDesktopApp(root)
    root.mainloop()


if __name__ == "__main__":
    main()
