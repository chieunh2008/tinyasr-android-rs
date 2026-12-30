package com.tinyasr.stt;

/**
 * Thin JNI wrapper around the pure-Rust TinyASR speech-to-text library (libtinyasr_android.so).
 * Audio format: 16 kHz mono float32 PCM in [-1.0, 1.0].
 */
public final class NativeAsr {
    static {
        System.loadLibrary("tinyasr_android");
    }

    private NativeAsr() {}

    public static native int nativeVersion();
    public static native String nativeLastError();

    public static native long nativeLoad(String asrPath, String vadPath, String paraPath, int threads);
    public static native void nativeFree(long modelsHandle);
    public static native String nativeGetLangs(long modelsHandle);

    public static native long nativeSessionNew(long modelsHandle, String lang, int beam, int lowCpu);
    public static native String nativeSessionPush(long sessionHandle, float[] pcm);
    public static native String nativeSessionFinish(long sessionHandle);
    public static native void nativeSessionFree(long sessionHandle);

    public static native long nativeFileNew(long modelsHandle, String lang, int beam);
    public static native void nativeFilePush(long fileHandle, float[] pcm);
    public static native void nativeFileFinish(long fileHandle);
    public static native String nativeFileNext(long fileHandle);
    public static native void nativeFileFree(long fileHandle);

    public static native long nativeLidLoad(String lidPath, String vadPath, int threads);
    public static native String nativeLidDetect(long lidHandle, float[] pcm, String candidates);
    public static native void nativeLidFree(long lidHandle);
}
