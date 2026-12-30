package com.tinyasr.stt;

import android.Manifest;
import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.MediaRecorder;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.text.style.StyleSpan;
import android.view.View;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Minimal, on-device Speech-to-Text Activity powered by TinyASR in Rust.
 */
public class MainActivity extends Activity {
    private static final int SAMPLE_RATE = 16000;
    private static final int CHUNK_SAMPLES = 3200; // 200 ms
    private static final int REQ_RECORD_AUDIO = 1001;

    private Spinner langSpinner;
    private TextView statusText;
    private ProgressBar downloadProgress;
    private ScrollView transcriptScroll;
    private TextView transcriptText;
    private Button recordBtn;
    private Button copyBtn;
    private Button clearBtn;

    private ModelManager modelManager;
    private List<ModelManager.LangEntry> languages;
    private ModelManager.LangEntry selectedLang;

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final AtomicBoolean isRecording = new AtomicBoolean(false);
    private final AtomicBoolean isBusy = new AtomicBoolean(false);

    private long modelsHandle = 0;
    private String loadedPack = null;

    private final StringBuilder committedText = new StringBuilder();
    private String partialText = "";

    private Thread workerThread;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        langSpinner = findViewById(R.id.langSpinner);
        statusText = findViewById(R.id.statusText);
        downloadProgress = findViewById(R.id.downloadProgress);
        transcriptScroll = findViewById(R.id.transcriptScroll);
        transcriptText = findViewById(R.id.transcriptText);
        recordBtn = findViewById(R.id.recordBtn);
        copyBtn = findViewById(R.id.copyBtn);
        clearBtn = findViewById(R.id.clearBtn);

        modelManager = new ModelManager(this);
        languages = ModelManager.getLanguages();
        selectedLang = languages.get(0);

        ArrayAdapter<ModelManager.LangEntry> adapter = new ArrayAdapter<>(
                this, android.R.layout.simple_spinner_item, languages);
        adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        langSpinner.setAdapter(adapter);

        langSpinner.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            @Override
            public void onItemSelected(AdapterView<?> parent, View view, int pos, long id) {
                selectedLang = languages.get(pos);
                updateStatusReady();
            }

            @Override
            public void onNothingSelected(AdapterView<?> parent) {}
        });

        recordBtn.setOnClickListener(v -> toggleRecording());
        copyBtn.setOnClickListener(v -> copyTranscript());
        clearBtn.setOnClickListener(v -> clearTranscript());

        updateStatusReady();
    }

    private void updateStatusReady() {
        if (isRecording.get() || isBusy.get()) return;
        String note = modelManager.isReady(selectedLang.pack)
                ? "Sẵn sàng (đã tải mô hình " + selectedLang.pack + ")"
                : "Sẵn sàng (sẽ tải mô hình " + selectedLang.pack + " lần đầu)";
        statusText.setText(note);
        statusText.setTextColor(getColor(R.color.accent));
    }

    private void toggleRecording() {
        if (isRecording.get()) {
            isRecording.set(false);
            statusText.setText(R.string.status_finishing);
            recordBtn.setEnabled(false);
            return;
        }
        if (isBusy.get()) {
            return;
        }
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, REQ_RECORD_AUDIO);
            return;
        }
        startRecordingWorkflow(selectedLang);
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        if (requestCode == REQ_RECORD_AUDIO) {
            if (grantResults.length > 0 && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
                startRecordingWorkflow(selectedLang);
            } else {
                Toast.makeText(this, R.string.mic_permission_needed, Toast.LENGTH_LONG).show();
            }
        }
    }

    private void startRecordingWorkflow(final ModelManager.LangEntry lang) {
        isBusy.set(true);
        recordBtn.setEnabled(false);
        langSpinner.setEnabled(false);

        workerThread = new Thread(() -> {
            long sessionHandle = 0;
            AudioRecord recorder = null;
            try {
                // 1. Ensure model pack is downloaded and cached
                if (!modelManager.isReady(lang.pack)) {
                    mainHandler.post(() -> {
                        statusText.setText("Đang tải mô hình " + lang.pack + "…");
                        statusText.setTextColor(getColor(R.color.accent));
                        downloadProgress.setVisibility(View.VISIBLE);
                        downloadProgress.setProgress(0);
                    });

                    modelManager.ensureReady(lang.pack, (fileName, pct, loaded, total) ->
                            mainHandler.post(() -> {
                                if (pct >= 0) {
                                    downloadProgress.setIndeterminate(false);
                                    downloadProgress.setProgress(pct);
                                    statusText.setText("Đang tải " + fileName + ": " + pct + "%");
                                } else {
                                    downloadProgress.setIndeterminate(true);
                                    statusText.setText("Đang tải " + fileName + "…");
                                }
                            }));
                }

                // 2. Load Rust TinyASR models (reuse if same pack)
                mainHandler.post(() -> {
                    downloadProgress.setVisibility(View.GONE);
                    statusText.setText(R.string.status_loading);
                });

                if (modelsHandle == 0 || !lang.pack.equals(loadedPack)) {
                    if (modelsHandle != 0) {
                        NativeAsr.nativeFree(modelsHandle);
                        modelsHandle = 0;
                        loadedPack = null;
                    }
                    int threads = Math.max(1, Math.min(4, Runtime.getRuntime().availableProcessors() / 2));
                    String asrPath = modelManager.getFile(lang.pack + ".tzf").getAbsolutePath();
                    String vadPath = modelManager.getFile(ModelManager.VAD_FILE).getAbsolutePath();
                    String paraPath = modelManager.getFile(ModelManager.PARA_FILE).getAbsolutePath();
                    modelsHandle = NativeAsr.nativeLoad(asrPath, vadPath, paraPath, threads);
                    if (modelsHandle == 0) {
                        throw new RuntimeException("Không thể nạp mô hình: " + NativeAsr.nativeLastError());
                    }
                    loadedPack = lang.pack;
                }

                // 3. Create live streaming session (beam=2, lowCpu=1 for fast mobile inference)
                sessionHandle = NativeAsr.nativeSessionNew(modelsHandle, lang.code, 2, 1);
                if (sessionHandle == 0) {
                    throw new RuntimeException("Không thể khởi tạo phiên STT: " + NativeAsr.nativeLastError());
                }

                // 4. Start AudioRecord (16 kHz mono 16-bit PCM)
                int minBuf = AudioRecord.getMinBufferSize(
                        SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
                int bufSize = Math.max(minBuf * 2, CHUNK_SAMPLES * 4);
                recorder = new AudioRecord(
                        MediaRecorder.AudioSource.VOICE_RECOGNITION,
                        SAMPLE_RATE,
                        AudioFormat.CHANNEL_IN_MONO,
                        AudioFormat.ENCODING_PCM_16BIT,
                        bufSize);

                if (recorder.getState() != AudioRecord.STATE_INITIALIZED) {
                    throw new RuntimeException("Không thể khởi tạo microphone.");
                }

                isRecording.set(true);
                recorder.startRecording();

                mainHandler.post(() -> {
                    statusText.setText(R.string.status_listening);
                    statusText.setTextColor(getColor(R.color.danger));
                    recordBtn.setText(R.string.btn_stop);
                    recordBtn.setBackgroundResource(R.drawable.btn_record_active);
                    recordBtn.setEnabled(true);
                });

                short[] pcm16 = new short[CHUNK_SAMPLES];
                float[] pcmF32 = new float[CHUNK_SAMPLES];

                while (isRecording.get()) {
                    int read = recorder.read(pcm16, 0, CHUNK_SAMPLES);
                    if (read > 0) {
                        for (int i = 0; i < read; i++) {
                            pcmF32[i] = pcm16[i] / 32768.0f;
                        }
                        float[] slice = (read == CHUNK_SAMPLES) ? pcmF32 : java.util.Arrays.copyOf(pcmF32, read);
                        String json = NativeAsr.nativeSessionPush(sessionHandle, slice);
                        applyEventsJson(json);
                    }
                }

                // 5. Finish and flush remaining words
                String finalJson = NativeAsr.nativeSessionFinish(sessionHandle);
                applyEventsJson(finalJson);

            } catch (Exception e) {
                final String msg = e.getMessage() != null ? e.getMessage() : e.toString();
                mainHandler.post(() -> {
                    statusText.setText("Lỗi: " + msg);
                    statusText.setTextColor(getColor(R.color.danger));
                    downloadProgress.setVisibility(View.GONE);
                    Toast.makeText(MainActivity.this, msg, Toast.LENGTH_LONG).show();
                });
            } finally {
                if (recorder != null) {
                    try {
                        if (recorder.getRecordingState() == AudioRecord.RECORDSTATE_RECORDING) {
                            recorder.stop();
                        }
                    } catch (Exception ignored) {}
                    recorder.release();
                }
                if (sessionHandle != 0) {
                    NativeAsr.nativeSessionFree(sessionHandle);
                }
                isRecording.set(false);
                isBusy.set(false);
                mainHandler.post(() -> {
                    recordBtn.setText(R.string.btn_record);
                    recordBtn.setBackgroundResource(R.drawable.btn_record);
                    recordBtn.setEnabled(true);
                    langSpinner.setEnabled(true);
                    partialText = "";
                    renderTranscript();
                    if (!statusText.getText().toString().startsWith("Lỗi:")) {
                        updateStatusReady();
                    }
                });
            }
        });
        workerThread.start();
    }

    private void applyEventsJson(String json) {
        if (json == null || json.isEmpty() || "[]".equals(json)) {
            return;
        }
        try {
            JSONArray arr = new JSONArray(json);
            boolean changed = false;
            for (int i = 0; i < arr.length(); i++) {
                JSONObject ev = arr.getJSONObject(i);
                String type = ev.optString("type");
                if ("commit".equals(type)) {
                    appendWords(committedText, ev.optJSONArray("words"));
                    partialText = "";
                    changed = true;
                } else if ("replace".equals(type)) {
                    committedText.setLength(0);
                    appendWords(committedText, ev.optJSONArray("words"));
                    partialText = "";
                    changed = true;
                } else if ("partial".equals(type)) {
                    StringBuilder pb = new StringBuilder();
                    appendWords(pb, ev.optJSONArray("open"));
                    appendWords(pb, ev.optJSONArray("tail"));
                    partialText = pb.toString();
                    changed = true;
                }
            }
            if (changed) {
                mainHandler.post(this::renderTranscript);
            }
        } catch (Exception ignored) {}
    }

    private static void appendWords(StringBuilder sb, JSONArray words) {
        if (words == null) return;
        for (int i = 0; i < words.length(); i++) {
            JSONObject w = words.optJSONObject(i);
            if (w == null) continue;
            String text = w.optString("text");
            boolean join = w.optBoolean("join", false);
            if (!join && sb.length() > 0 && sb.charAt(sb.length() - 1) != ' ' && sb.charAt(sb.length() - 1) != '\n') {
                sb.append(' ');
            }
            sb.append(text);
        }
    }

    private void renderTranscript() {
        boolean empty = committedText.length() == 0 && partialText.isEmpty();
        copyBtn.setEnabled(committedText.length() > 0);

        if (empty) {
            transcriptText.setText(R.string.placeholder);
            transcriptText.setTextColor(getColor(R.color.text_secondary));
            return;
        }

        transcriptText.setTextColor(getColor(R.color.text_primary));
        SpannableStringBuilder ssb = new SpannableStringBuilder();
        ssb.append(committedText);

        if (!partialText.isEmpty()) {
            if (ssb.length() > 0 && ssb.charAt(ssb.length() - 1) != ' ' && ssb.charAt(ssb.length() - 1) != '\n') {
                ssb.append(' ');
            }
            int start = ssb.length();
            ssb.append(partialText);
            int end = ssb.length();
            ssb.setSpan(new ForegroundColorSpan(getColor(R.color.partial_text)), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            ssb.setSpan(new StyleSpan(Typeface.ITALIC), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }

        transcriptText.setText(ssb);
        transcriptScroll.post(() -> transcriptScroll.fullScroll(View.FOCUS_DOWN));
    }

    private void copyTranscript() {
        String text = committedText.toString().trim();
        if (text.isEmpty()) return;
        ClipboardManager cb = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        if (cb != null) {
            cb.setPrimaryClip(ClipData.newPlainText("TinyASR Transcript", text));
            Toast.makeText(this, R.string.copied, Toast.LENGTH_SHORT).show();
        }
    }

    private void clearTranscript() {
        committedText.setLength(0);
        partialText = "";
        renderTranscript();
    }

    @Override
    protected void onDestroy() {
        isRecording.set(false);
        if (modelsHandle != 0) {
            NativeAsr.nativeFree(modelsHandle);
            modelsHandle = 0;
        }
        super.onDestroy();
    }
}
