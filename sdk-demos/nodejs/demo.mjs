// Minimal Node.js demo for TinyASR SDK using koffi FFI.
// Install: npm install koffi
import path from "node:path";
import { fileURLToPath } from "node:url";
import koffi from "koffi";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const libName = process.platform === "win32" ? "tinyasr_sdk.dll" : "libtinyasr_sdk.so";
const libPath = path.resolve(__dirname, "../../rust/target/release", libName);

const lib = koffi.load(libPath);

const tinyasr_sdk_version = lib.func("uint32 tinyasr_sdk_version()");
const tinyasr_filter_new = lib.func("void *tinyasr_filter_new(float sample_rate, int preset)");
const tinyasr_filter_process = lib.func("void tinyasr_filter_process(void *filter, _Inout_ float *pcm, size_t len)");
const tinyasr_filter_free = lib.func("void tinyasr_filter_free(void *filter)");

function rms(buf, start = 0) {
  let sum = 0;
  for (let i = start; i < buf.length; i++) sum += buf[i] * buf[i];
  return Math.sqrt(sum / (buf.length - start));
}

console.log(`[Node.js Demo] TinyASR SDK version: ${tinyasr_sdk_version()}`);

// Demo input audio filter (DC offset + 20 Hz rumble)
const n = 8000;
const pcm = new Float32Array(n);
for (let i = 0; i < n; i++) {
  pcm[i] = 0.3 + 0.2 * Math.sin((2 * Math.PI * 20 * i) / 16000);
}
const before = rms(pcm, 4000);

const flt = tinyasr_filter_new(16000.0, 1); // 1 = TINYASR_FILTER_SPEECH
tinyasr_filter_process(flt, pcm, n);
const after = rms(pcm, 4000);
tinyasr_filter_free(flt);

console.log(`[Node.js Demo] Rumble+DC filter RMS: ${before.toFixed(4)} -> ${after.toFixed(4)}`);
