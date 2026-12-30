package com.tinyasr.stt;

import android.content.Context;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;
import java.util.List;
import java.util.zip.GZIPInputStream;

/**
 * Manages downloading, gzip-decompressing, and caching TelegramMessenger/TinyASR models.
 * Base URL matches mrfakename/tinyasr (HuggingFace Space).
 */
public final class ModelManager {
    public static final String HUB_BASE =
            "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/";

    public static final String VAD_FILE = "silero_vad.onnx";
    public static final String PARA_FILE = "tinypar.tpar";

    public static final class LangEntry {
        public final String code;
        public final String pack;
        public final String label;

        public LangEntry(String code, String pack, String label) {
            this.code = code;
            this.pack = pack;
            this.label = label;
        }

        @Override
        public String toString() {
            return label;
        }
    }

    public interface ProgressListener {
        void onProgress(String fileName, int percent, long loadedBytes, long totalBytes);
    }

    private final File modelsDir;

    public ModelManager(Context context) {
        this.modelsDir = new File(context.getFilesDir(), "models");
        if (!modelsDir.exists()) {
            modelsDir.mkdirs();
        }
    }

    public File getFile(String name) {
        return new File(modelsDir, name);
    }

    public boolean isReady(String pack) {
        File asr = getFile(pack + ".tzf");
        File vad = getFile(VAD_FILE);
        return asr.exists() && asr.length() > 1024 && vad.exists() && vad.length() > 1024;
    }

    public void ensureReady(String pack, ProgressListener listener) throws IOException {
        ensureDownloaded(VAD_FILE, listener);
        ensureDownloaded(PARA_FILE, listener);
        ensureDownloaded(pack + ".tzf", listener);
    }

    public void ensureDownloaded(String name, ProgressListener listener) throws IOException {
        File target = getFile(name);
        if (target.exists() && target.length() > 1024) {
            return;
        }

        File tmpGz = new File(modelsDir, name + ".gz.part");
        File tmpOut = new File(modelsDir, name + ".part");
        String urlStr = HUB_BASE + name + ".gz";

        HttpURLConnection conn = null;
        try {
            conn = (HttpURLConnection) new URL(urlStr).openConnection();
            conn.setConnectTimeout(15000);
            conn.setReadTimeout(30000);
            conn.setInstanceFollowRedirects(true);
            int code = conn.getResponseCode();
            if (code != HttpURLConnection.HTTP_OK) {
                throw new IOException("HTTP " + code + " khi tải " + name);
            }

            long total = conn.getContentLengthLong();
            long loaded = 0;
            byte[] buf = new byte[32 * 1024];

            try (InputStream in = new BufferedInputStream(conn.getInputStream());
                 OutputStream out = new BufferedOutputStream(new FileOutputStream(tmpGz))) {
                int n;
                int lastPct = -1;
                while ((n = in.read(buf)) != -1) {
                    out.write(buf, 0, n);
                    loaded += n;
                    int pct = total > 0 ? (int) Math.min(99, (loaded * 100L) / total) : -1;
                    if (listener != null && pct != lastPct) {
                        lastPct = pct;
                        listener.onProgress(name, pct, loaded, total);
                    }
                }
            }

            // Decompress gzip -> target
            try (InputStream in = new GZIPInputStream(new BufferedInputStream(new FileInputStream(tmpGz)));
                 OutputStream out = new BufferedOutputStream(new FileOutputStream(tmpOut))) {
                int n;
                while ((n = in.read(buf)) != -1) {
                    out.write(buf, 0, n);
                }
            }

            if (target.exists()) {
                target.delete();
            }
            if (!tmpOut.renameTo(target)) {
                throw new IOException("Không thể lưu mô hình " + name);
            }
            if (listener != null) {
                listener.onProgress(name, 100, target.length(), target.length());
            }
        } finally {
            if (conn != null) conn.disconnect();
            if (tmpGz.exists()) tmpGz.delete();
            if (tmpOut.exists()) tmpOut.delete();
        }
    }

    public static List<LangEntry> getLanguages() {
        List<LangEntry> list = new ArrayList<>();
        // Vietnamese first as default
        list.add(new LangEntry("vi", "vi", "Tiếng Việt (Vietnamese)"));
        list.add(new LangEntry("en", "en-ru-uk", "English"));
        list.add(new LangEntry("zh-Hans", "zh", "简体中文 (Chinese Simplified)"));
        list.add(new LangEntry("zh-Hant", "zh", "繁體中文 (Chinese Traditional)"));
        list.add(new LangEntry("yue", "yue", "廣東話 (Cantonese)"));
        list.add(new LangEntry("ja", "ja", "日本語 (Japanese)"));
        list.add(new LangEntry("ko", "ko", "한국어 (Korean)"));
        list.add(new LangEntry("fr", "fr-de", "Français (French)"));
        list.add(new LangEntry("de", "fr-de", "Deutsch (German)"));
        list.add(new LangEntry("es", "en-es-it-pt", "Español (Spanish)"));
        list.add(new LangEntry("it", "en-es-it-pt", "Italiano (Italian)"));
        list.add(new LangEntry("pt", "en-es-it-pt", "Português (Portuguese)"));
        list.add(new LangEntry("ru", "en-ru-uk", "Русский (Russian)"));
        list.add(new LangEntry("uk", "en-ru-uk", "Українська (Ukrainian)"));
        list.add(new LangEntry("th", "th-lo", "ไทย (Thai)"));
        list.add(new LangEntry("lo", "th-lo", "ລາວ (Lao)"));
        list.add(new LangEntry("km", "en-km", "ខ្មែរ (Khmer)"));
        list.add(new LangEntry("my", "my", "မြန်မာ (Burmese)"));
        list.add(new LangEntry("id", "id-ms", "Bahasa Indonesia"));
        list.add(new LangEntry("ms", "id-ms", "Bahasa Melayu (Malay)"));
        list.add(new LangEntry("hi", "hi-mr-ur", "हिन्दी (Hindi)"));
        list.add(new LangEntry("ur", "hi-mr-ur", "اردو (Urdu)"));
        list.add(new LangEntry("ar", "ar", "العربية (Arabic)"));
        list.add(new LangEntry("tr", "tr-az", "Türkçe (Turkish)"));
        list.add(new LangEntry("pl", "pl-cs-sk", "Polski (Polish)"));
        list.add(new LangEntry("cs", "pl-cs-sk", "Čeština (Czech)"));
        list.add(new LangEntry("sk", "pl-cs-sk", "Slovenčina (Slovak)"));
        list.add(new LangEntry("nl", "nl-sv-no-da-is-af", "Nederlands (Dutch)"));
        list.add(new LangEntry("sv", "nl-sv-no-da-is-af", "Svenska (Swedish)"));
        list.add(new LangEntry("da", "nl-sv-no-da-is-af", "Dansk (Danish)"));
        list.add(new LangEntry("no-Bokmål", "nl-sv-no-da-is-af", "Norsk bokmål"));
        list.add(new LangEntry("fi", "hu-fi-et", "Suomi (Finnish)"));
        list.add(new LangEntry("hu", "hu-fi-et", "Magyar (Hungarian)"));
        list.add(new LangEntry("ro", "ro-sq", "Română (Romanian)"));
        list.add(new LangEntry("el", "el", "Ελληνικά (Greek)"));
        list.add(new LangEntry("he", "he", "עברית (Hebrew)"));
        list.add(new LangEntry("fa", "fa", "فارسی (Persian)"));
        list.add(new LangEntry("bn", "bn", "বাংলা (Bengali)"));
        list.add(new LangEntry("ta", "ta-te-kn-ml", "தமிழ் (Tamil)"));
        list.add(new LangEntry("te", "ta-te-kn-ml", "తెలుగు (Telugu)"));
        list.add(new LangEntry("bg", "bg-sr-hr-bs-sl-mk", "Български (Bulgarian)"));
        list.add(new LangEntry("hr", "bg-sr-hr-bs-sl-mk", "Hrvatski (Croatian)"));
        list.add(new LangEntry("sr", "bg-sr-hr-bs-sl-mk", "Српски (Serbian)"));
        list.add(new LangEntry("kk", "kk-ky", "Қазақша (Kazakh)"));
        list.add(new LangEntry("uz-Latn", "uz", "Oʻzbekcha (Uzbek)"));
        list.add(new LangEntry("mn", "mn", "Монгол (Mongolian)"));
        return list;
    }
}
