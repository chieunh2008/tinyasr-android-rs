using System;
using System.Runtime.InteropServices;

internal static class TinyAsrNative
{
    private const string LibName = "tinyasr_sdk";

    public const int FilterOff = 0;
    public const int FilterSpeech = 1;
    public const int FilterNoisy = 2;

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern uint tinyasr_sdk_version();

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_last_error();

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void tinyasr_sdk_string_free(IntPtr ptr);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_filter_new(float sampleRate, int preset);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void tinyasr_filter_process(IntPtr filter, [In, Out] float[] pcm, UIntPtr len);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void tinyasr_filter_free(IntPtr filter);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_load(string asrPath, string vadPath, string paraPath, int threads);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_langs(IntPtr models);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void tinyasr_sdk_free(IntPtr models);

    public static string ReadAndFree(IntPtr ptr)
    {
        if (ptr == IntPtr.Zero) return string.Empty;
        try
        {
            return Marshal.PtrToStringUTF8(ptr) ?? string.Empty;
        }
        finally
        {
            tinyasr_sdk_string_free(ptr);
        }
    }
}

internal static class Program
{
    private static double Rms(float[] buf, int offset, int count)
    {
        double sum = 0;
        for (int i = offset; i < offset + count; i++) sum += buf[i] * buf[i];
        return Math.Sqrt(sum / count);
    }

    private static void Main(string[] args)
    {
        Console.WriteLine($"[C# Demo] TinyASR SDK version: {TinyAsrNative.tinyasr_sdk_version()}");

        // 1. Demo input audio filter (DC offset + 20 Hz rumble)
        const int n = 8000;
        var pcm = new float[n];
        for (int i = 0; i < n; i++)
        {
            pcm[i] = 0.30f + 0.20f * MathF.Sin(2f * MathF.PI * 20f * i / 16000f);
        }
        double before = Rms(pcm, 4000, 4000);

        IntPtr filter = TinyAsrNative.tinyasr_filter_new(16000f, TinyAsrNative.FilterSpeech);
        TinyAsrNative.tinyasr_filter_process(filter, pcm, (UIntPtr)n);
        double after = Rms(pcm, 4000, 4000);
        TinyAsrNative.tinyasr_filter_free(filter);

        Console.WriteLine($"[C# Demo] Rumble+DC filter RMS: {before:F4} -> {after:F4}");

        // 2. Optional model loading
        if (args.Length >= 2)
        {
            IntPtr m = TinyAsrNative.tinyasr_sdk_load(args[0], args[1], "", 4);
            if (m == IntPtr.Zero)
            {
                Console.Error.WriteLine("Load failed: " + TinyAsrNative.ReadAndFree(TinyAsrNative.tinyasr_sdk_last_error()));
                Environment.Exit(1);
            }
            string langs = TinyAsrNative.ReadAndFree(TinyAsrNative.tinyasr_sdk_langs(m));
            Console.WriteLine($"[C# Demo] Loaded model languages: {langs}");
            TinyAsrNative.tinyasr_sdk_free(m);
        }
        else
        {
            Console.WriteLine("[C# Demo] Pass <model.tzf> <silero_vad.onnx> to also test model loading.");
        }
    }
}
