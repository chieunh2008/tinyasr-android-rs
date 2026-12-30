#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ANDROID_HOME="${ANDROID_HOME:-/opt/android-sdk}"
NDK_DIR="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}"
BUILD_TOOLS="${BUILD_TOOLS:-$ANDROID_HOME/build-tools/35.0.0}"
ANDROID_JAR="$ANDROID_HOME/platforms/android-35/android.jar"
TOOLCHAIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64/bin"
API_LEVEL=24

OUT_DIR="$ROOT/build"
APK_UNALIGNED="$OUT_DIR/tinyasr-stt-unaligned.apk"
APK_ALIGNED="$OUT_DIR/tinyasr-stt-aligned.apk"
APK_FINAL="$OUT_DIR/tinyasr-stt.apk"
KEYSTORE="$OUT_DIR/debug.keystore"

# ABIs to build (override via ABIS="arm64-v8a" ./build.sh)
ABIS="${ABIS:-arm64-v8a x86_64}"

echo "==> Checking toolchain"
test -d "$TOOLCHAIN" || { echo "NDK toolchain not found at $TOOLCHAIN"; exit 1; }
test -f "$ANDROID_JAR" || { echo "android.jar not found at $ANDROID_JAR"; exit 1; }
test -x "$BUILD_TOOLS/aapt2" || { echo "aapt2 not found at $BUILD_TOOLS/aapt2"; exit 1; }

rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR/res_compiled" "$OUT_DIR/gen" "$OUT_DIR/classes" "$OUT_DIR/dex" "$OUT_DIR/apk/lib"

echo "==> Cross-compiling Rust library (tinyasr-android)"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/aarch64-linux-android${API_LEVEL}-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$TOOLCHAIN/x86_64-linux-android${API_LEVEL}-clang"
export AR_aarch64_linux_android="$TOOLCHAIN/llvm-ar"
export AR_x86_64_linux_android="$TOOLCHAIN/llvm-ar"

for abi in $ABIS; do
    case "$abi" in
        arm64-v8a)
            TARGET="aarch64-linux-android"
            ;;
        x86_64)
            TARGET="x86_64-linux-android"
            ;;
        *)
            echo "Unsupported ABI: $abi"
            exit 1
            ;;
    esac
    echo "    Building $abi ($TARGET)..."
    cargo build \
        --manifest-path "$ROOT/rust/Cargo.toml" \
        -p tinyasr-android \
        --release \
        --target "$TARGET"
    mkdir -p "$OUT_DIR/apk/lib/$abi"
    cp "$ROOT/rust/target/$TARGET/release/libtinyasr_android.so" "$OUT_DIR/apk/lib/$abi/"
done

echo "==> Compiling Android resources (aapt2)"
"$BUILD_TOOLS/aapt2" compile \
    --dir "$ROOT/android/src/main/res" \
    -o "$OUT_DIR/res_compiled.zip"

"$BUILD_TOOLS/aapt2" link \
    -I "$ANDROID_JAR" \
    --manifest "$ROOT/android/src/main/AndroidManifest.xml" \
    --java "$OUT_DIR/gen" \
    -o "$APK_UNALIGNED" \
    --auto-add-overlay \
    "$OUT_DIR/res_compiled.zip"

echo "==> Compiling Java sources (javac)"
find "$ROOT/android/src/main/java" "$OUT_DIR/gen" -name "*.java" > "$OUT_DIR/sources.txt"
javac \
    --release 11 \
    -classpath "$ANDROID_JAR" \
    -d "$OUT_DIR/classes" \
    @"$OUT_DIR/sources.txt"

echo "==> Converting bytecode to DEX (d8)"
"$BUILD_TOOLS/d8" \
    --lib "$ANDROID_JAR" \
    --min-api "$API_LEVEL" \
    --output "$OUT_DIR/dex" \
    $(find "$OUT_DIR/classes" -name "*.class")

echo "==> Packaging classes.dex and native Rust libs into APK"
cp "$OUT_DIR/dex/classes.dex" "$OUT_DIR/apk/"
(cd "$OUT_DIR/apk" && zip -q -u -r "$APK_UNALIGNED" classes.dex lib)

echo "==> Aligning APK (zipalign)"
"$BUILD_TOOLS/zipalign" -f -p 4 "$APK_UNALIGNED" "$APK_ALIGNED"

echo "==> Signing APK (apksigner)"
if [ ! -f "$KEYSTORE" ]; then
    keytool -genkeypair \
        -v \
        -keystore "$KEYSTORE" \
        -storepass android \
        -alias androiddebugkey \
        -keypass android \
        -keyalg RSA \
        -keysize 2048 \
        -validity 10000 \
        -dname "CN=TinyASR Debug,O=Android,C=VN" >/dev/null 2>&1
fi

"$BUILD_TOOLS/apksigner" sign \
    --ks "$KEYSTORE" \
    --ks-pass pass:android \
    --key-pass pass:android \
    --ks-key-alias androiddebugkey \
    --out "$APK_FINAL" \
    "$APK_ALIGNED"

echo "==> Verifying APK signature"
"$BUILD_TOOLS/apksigner" verify --verbose "$APK_FINAL" | head -n 10

echo "==> Built APK: $APK_FINAL"
ls -lh "$APK_FINAL"
