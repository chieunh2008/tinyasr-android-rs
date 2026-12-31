// TinyASR Node.js Realtime Web UI Demo (koffi FFI + built-in HTTP server).
// Install: npm install
// Run:     node demo.mjs [--port 8766] [--no-browser] [--cli]

import { exec } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import path from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";
import koffi from "koffi";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_UI_PATH = fs.existsSync(path.resolve(__dirname, "web-ui/index.html"))
  ? path.resolve(__dirname, "web-ui/index.html")
  : path.resolve(__dirname, "../web-ui/index.html");
const DEFAULT_MODELS_DIR = path.resolve(__dirname, ".models");

const HUB_BASE =
  "https://huggingface.co/TelegramMessenger/TinyASR/resolve/" +
  "7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/";
const VAD_FILE = "silero_vad.onnx";
const PARA_FILE = "tinypar.tpar";

const LANGUAGES = [
  { code: "vi", pack: "vi", label: "Tiếng Việt (Vietnamese)" },
  { code: "en", pack: "en-ru-uk", label: "English" },
  { code: "zh-Hans", pack: "zh", label: "简体中文 (Chinese Simplified)" },
  { code: "zh-Hant", pack: "zh", label: "繁體中文 (Chinese Traditional)" },
  { code: "ja", pack: "ja", label: "日本語 (Japanese)" },
  { code: "ko", pack: "ko", label: "한국어 (Korean)" },
  { code: "fr", pack: "fr-de", label: "Français (French)" },
  { code: "de", pack: "fr-de", label: "Deutsch (German)" },
  { code: "es", pack: "en-es-it-pt", label: "Español (Spanish)" },
  { code: "ru", pack: "en-ru-uk", label: "Русский (Russian)" },
  { code: "th", pack: "th-lo", label: "ไทย (Thai)" },
  { code: "id", pack: "id-ms", label: "Bahasa Indonesia" },
];

function findLibraryPath() {
  const libName = process.platform === "win32" ? "tinyasr_sdk.dll" : "libtinyasr_sdk.so";
  const candidates = [
    path.resolve(__dirname, "../../rust/target/release", libName),
    path.resolve(__dirname, libName),
    path.resolve(process.cwd(), libName),
  ];
  for (const p of candidates) {
    if (fs.existsSync(p)) return p;
  }
  throw new Error(
    `Không tìm thấy ${libName}. Hãy build trước:\n` +
      "  cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk --release"
  );
}

const lib = koffi.load(findLibraryPath());

const tinyasr_sdk_version = lib.func("uint32 tinyasr_sdk_version()");
const tinyasr_sdk_last_error = lib.func("void *tinyasr_sdk_last_error()");
const tinyasr_sdk_string_free = lib.func("void tinyasr_sdk_string_free(void *s)");

const tinyasr_filter_new = lib.func("void *tinyasr_filter_new(float sample_rate, int preset)");
const tinyasr_filter_process = lib.func("void tinyasr_filter_process(void *filter, _Inout_ float *pcm, size_t len)");
const tinyasr_filter_free = lib.func("void tinyasr_filter_free(void *filter)");

const tinyasr_sdk_load = lib.func(
  "void *tinyasr_sdk_load(const char *asr_path, const char *vad_path, const char *para_path, int threads)"
);
const tinyasr_sdk_langs = lib.func("void *tinyasr_sdk_langs(void *models)");
const tinyasr_sdk_free = lib.func("void tinyasr_sdk_free(void *models)");

const tinyasr_sdk_session_new = lib.func(
  "void *tinyasr_sdk_session_new(void *models, const char *lang, int beam, int low_cpu, int filter_preset)"
);
const tinyasr_sdk_session_push = lib.func(
  "void *tinyasr_sdk_session_push(void *session, const float *pcm, size_t len)"
);
const tinyasr_sdk_session_finish = lib.func("void *tinyasr_sdk_session_finish(void *session)");
const tinyasr_sdk_session_free = lib.func("void tinyasr_sdk_session_free(void *session)");

function readAndFree(ptr) {
  if (!ptr) return "";
  try {
    return koffi.decode(ptr, "string");
  } finally {
    tinyasr_sdk_string_free(ptr);
  }
}

function runCliCheck() {
  const rms = (buf, start = 0) => {
    let sum = 0;
    for (let i = start; i < buf.length; i++) sum += buf[i] * buf[i];
    return Math.sqrt(sum / (buf.length - start));
  };

  console.log(`[Node.js Demo] TinyASR SDK version: ${tinyasr_sdk_version()}`);
  const n = 8000;
  const pcm = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    pcm[i] = 0.3 + 0.2 * Math.sin((2 * Math.PI * 20 * i) / 16000);
  }
  const before = rms(pcm, 4000);
  const flt = tinyasr_filter_new(16000.0, 1);
  tinyasr_filter_process(flt, pcm, n);
  const after = rms(pcm, 4000);
  tinyasr_filter_free(flt);
  console.log(`[Node.js Demo] Rumble+DC filter RMS: ${before.toFixed(4)} -> ${after.toFixed(4)}`);
}

// ------------------------------------------------------------------ Model Downloader

function httpGetFollowRedirects(url, maxRedirects = 6) {
  return new Promise((resolve, reject) => {
    const client = url.startsWith("https:") ? https : http;
    const req = client.get(url, { headers: { "User-Agent": "TinyASR-Demo/1.0" } }, (res) => {
      if (
        res.statusCode >= 300 &&
        res.statusCode < 400 &&
        res.headers.location &&
        maxRedirects > 0
      ) {
        res.resume();
        const nextUrl = new URL(res.headers.location, url).toString();
        resolve(httpGetFollowRedirects(nextUrl, maxRedirects - 1));
        return;
      }
      if (res.statusCode !== 200) {
        res.resume();
        reject(new Error(`HTTP ${res.statusCode} khi tải ${url}`));
        return;
      }
      resolve(res);
    });
    req.on("error", reject);
  });
}

async function ensureDownloaded(modelsDir, name, onProgress) {
  fs.mkdirSync(modelsDir, { recursive: true });
  const target = path.join(modelsDir, name);
  if (fs.existsSync(target) && fs.statSync(target).size > 1024) {
    return target;
  }

  const tmpGz = target + ".gz.part";
  const tmpOut = target + ".part";
  const url = HUB_BASE + name + ".gz";

  onProgress(`Đang tải ${name}...`, 0);
  try {
    const res = await httpGetFollowRedirects(url);
    const total = Number(res.headers["content-length"] || 0);
    let loaded = 0;
    let lastPct = -1;

    await new Promise((resolve, reject) => {
      const out = fs.createWriteStream(tmpGz);
      res.on("data", (chunk) => {
        loaded += chunk.length;
        if (total > 0) {
          const pct = Math.min(95, Math.floor((loaded * 95) / total));
          if (pct !== lastPct) {
            lastPct = pct;
            const mbL = (loaded / 1048576).toFixed(1);
            const mbT = (total / 1048576).toFixed(1);
            onProgress(`Đang tải ${name}... ${pct}% (${mbL}/${mbT} MB)`, pct);
          }
        }
      });
      res.pipe(out);
      res.on("error", reject);
      out.on("error", reject);
      out.on("finish", resolve);
    });

    onProgress(`Đang giải nén ${name}...`, 97);
    await new Promise((resolve, reject) => {
      const inp = fs.createReadStream(tmpGz);
      const gunzip = zlib.createGunzip();
      const out = fs.createWriteStream(tmpOut);
      inp.pipe(gunzip).pipe(out);
      inp.on("error", reject);
      gunzip.on("error", reject);
      out.on("error", reject);
      out.on("finish", resolve);
    });

    fs.renameSync(tmpOut, target);
    onProgress(`Đã sẵn sàng ${name}`, 100);
    return target;
  } finally {
    for (const p of [tmpGz, tmpOut]) {
      if (fs.existsSync(p)) {
        try {
          fs.unlinkSync(p);
        } catch (_) {}
      }
    }
  }
}

async function ensurePackModels(modelsDir, pack, onProgress) {
  const vad = await ensureDownloaded(modelsDir, VAD_FILE, onProgress);
  const para = await ensureDownloaded(modelsDir, PARA_FILE, onProgress);
  const asr = await ensureDownloaded(modelsDir, `${pack}.tzf`, onProgress);
  return { asr, vad, para };
}

// ------------------------------------------------------------------ Server State

function parseArgs(argv) {
  const opts = {
    host: "127.0.0.1",
    port: 8766,
    asr: "",
    vad: "",
    modelsDir: DEFAULT_MODELS_DIR,
    noBrowser: false,
    cli: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--cli") opts.cli = true;
    else if (a === "--no-browser") opts.noBrowser = true;
    else if (a === "--host" && argv[i + 1]) opts.host = argv[++i];
    else if (a === "--port" && argv[i + 1]) opts.port = Number(argv[++i]);
    else if (a === "--asr" && argv[i + 1]) opts.asr = argv[++i];
    else if (a === "--vad" && argv[i + 1]) opts.vad = argv[++i];
    else if (a === "--models-dir" && argv[i + 1]) opts.modelsDir = argv[++i];
  }
  return opts;
}

function openBrowser(url) {
  const cmd =
    process.platform === "win32"
      ? `start "" "${url}"`
      : process.platform === "darwin"
      ? `open "${url}"`
      : `xdg-open "${url}"`;
  exec(cmd, () => {});
}

function readRequestBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => resolve(Buffer.concat(chunks)));
    req.on("error", reject);
  });
}

function sendJson(res, status, obj) {
  const body = Buffer.from(JSON.stringify(obj), "utf-8");
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": body.length,
  });
  res.end(body);
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.cli) {
    runCliCheck();
    return;
  }

  let modelsPtr = null;
  let loadedKey = null;
  let sessionPtr = null;
  let progress = { active: false, message: "", percent: 0 };

  const setProgress = (message, percent, active = true) => {
    progress = { active, message, percent };
  };

  function freeSession() {
    if (sessionPtr) {
      tinyasr_sdk_session_free(sessionPtr);
      sessionPtr = null;
    }
  }

  function loadModels(asrPath, vadPath, paraPath) {
    const key = `${path.resolve(asrPath)}|${path.resolve(vadPath)}|${paraPath}`;
    if (modelsPtr && loadedKey === key) {
      const langsStr = readAndFree(tinyasr_sdk_langs(modelsPtr));
      return langsStr ? langsStr.split(",").filter(Boolean) : [];
    }
    freeSession();
    if (modelsPtr) {
      tinyasr_sdk_free(modelsPtr);
      modelsPtr = null;
      loadedKey = null;
    }
    const ptr = tinyasr_sdk_load(asrPath, vadPath, paraPath || "", 4);
    if (!ptr) {
      throw new Error(readAndFree(tinyasr_sdk_last_error()) || "Failed to load models");
    }
    modelsPtr = ptr;
    loadedKey = key;
    const langsStr = readAndFree(tinyasr_sdk_langs(modelsPtr));
    return langsStr ? langsStr.split(",").filter(Boolean) : [];
  }

  const server = http.createServer(async (req, res) => {
    try {
      if (req.method === "GET" && (req.url === "/" || req.url === "/index.html")) {
        const html = fs.readFileSync(WEB_UI_PATH);
        res.writeHead(200, {
          "Content-Type": "text/html; charset=utf-8",
          "Content-Length": html.length,
        });
        res.end(html);
        return;
      }

      if (req.method === "GET" && req.url === "/api/info") {
        sendJson(res, 200, {
          backend: "Node.js (koffi FFI + http)",
          sdk_version: tinyasr_sdk_version(),
          models_dir: opts.modelsDir,
          languages: LANGUAGES,
        });
        return;
      }

      if (req.method === "GET" && req.url === "/api/progress") {
        sendJson(res, 200, progress);
        return;
      }

      if (req.method === "POST" && req.url === "/api/start") {
        const raw = await readRequestBody(req);
        const body = JSON.parse(raw.toString("utf-8") || "{}");
        const lang = body.lang || "vi";
        const pack = body.pack || "vi";
        const filterPreset = Number(body.filter_preset ?? 1);
        let asrPath = (body.asr_path || opts.asr || "").trim();
        let vadPath = (body.vad_path || opts.vad || "").trim();
        let paraPath = "";

        if (!asrPath || !vadPath) {
          const paths = await ensurePackModels(opts.modelsDir, pack, (msg, pct) =>
            setProgress(msg, pct, true)
          );
          asrPath = paths.asr;
          vadPath = paths.vad;
          paraPath = paths.para;
        }

        setProgress("Đang nạp mô hình vào bộ nhớ...", 98, true);
        const langs = loadModels(asrPath, vadPath, paraPath);
        const chosenLang = !langs.length || langs.includes(lang) ? lang : langs[0];

        freeSession();
        sessionPtr = tinyasr_sdk_session_new(modelsPtr, chosenLang, 4, 0, filterPreset);
        if (!sessionPtr) {
          throw new Error(readAndFree(tinyasr_sdk_last_error()) || "Failed to create session");
        }
        setProgress("Đã sẵn sàng", 100, false);
        sendJson(res, 200, { ok: true, langs, lang: chosenLang });
        return;
      }

      if (req.method === "POST" && req.url === "/api/push") {
        const raw = await readRequestBody(req);
        if (!sessionPtr || raw.length < 4) {
          sendJson(res, 200, { events: [] });
          return;
        }
        const n = Math.floor(raw.length / 4);
        const pcm = new Float32Array(n);
        for (let i = 0; i < n; i++) {
          pcm[i] = raw.readFloatLE(i * 4);
        }
        const jsonStr = readAndFree(tinyasr_sdk_session_push(sessionPtr, pcm, n));
        const events = jsonStr ? JSON.parse(jsonStr) : [];
        sendJson(res, 200, { events });
        return;
      }

      if (req.method === "POST" && req.url === "/api/stop") {
        let events = [];
        if (sessionPtr) {
          const jsonStr = readAndFree(tinyasr_sdk_session_finish(sessionPtr));
          events = jsonStr ? JSON.parse(jsonStr) : [];
          freeSession();
        }
        sendJson(res, 200, { events });
        return;
      }

      sendJson(res, 404, { error: "Not found" });
    } catch (err) {
      setProgress(`Lỗi: ${err.message}`, 0, false);
      sendJson(res, 400, { ok: false, error: err.message });
    }
  });

  server.listen(opts.port, opts.host, () => {
    const url = `http://${opts.host}:${opts.port}`;
    console.log(`[TinyASR Node.js Web UI] SDK v${tinyasr_sdk_version()}`);
    console.log(`[TinyASR Node.js Web UI] Đang chạy tại: ${url}`);
    console.log("[TinyASR Node.js Web UI] Nhấn Ctrl+C để dừng.");
    if (!opts.noBrowser) openBrowser(url);
  });

  process.on("SIGINT", () => {
    freeSession();
    if (modelsPtr) {
      tinyasr_sdk_free(modelsPtr);
      modelsPtr = null;
    }
    server.close(() => process.exit(0));
  });
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
