using System.Collections.Concurrent;
using System.IO.Compression;
using System.Net.Http;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace TinyAsrDemo;

internal static class TinyAsrNative
{
    private const string LibName = "tinyasr_sdk";
    private static bool _resolverRegistered;

    public const int FilterOff = 0;
    public const int FilterSpeech = 1;
    public const int FilterNoisy = 2;

    public static void RegisterResolver()
    {
        if (_resolverRegistered) return;
        _resolverRegistered = true;
        NativeLibrary.SetDllImportResolver(typeof(TinyAsrNative).Assembly, (name, assembly, path) =>
        {
            if (name != LibName) return IntPtr.Zero;

            string fileName = OperatingSystem.IsWindows() ? "tinyasr_sdk.dll" : "libtinyasr_sdk.so";
            string baseDir = AppContext.BaseDirectory;
            string[] candidates =
            [
                Path.Combine(baseDir, fileName),
                Path.Combine(Directory.GetCurrentDirectory(), fileName),
                Path.GetFullPath(Path.Combine(baseDir, "..", "..", "..", "..", "..", "rust", "target", "release", fileName)),
                Path.GetFullPath(Path.Combine(Directory.GetCurrentDirectory(), "..", "..", "rust", "target", "release", fileName)),
            ];

            foreach (string c in candidates)
            {
                if (File.Exists(c) && NativeLibrary.TryLoad(c, out IntPtr handle))
                    return handle;
            }
            return IntPtr.Zero;
        });
    }

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern uint tinyasr_sdk_version();

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_last_error();

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void tinyasr_sdk_string_free(IntPtr ptr);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_load(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string asrPath,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string vadPath,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string paraPath,
        int threads);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_langs(IntPtr models);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void tinyasr_sdk_free(IntPtr models);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_session_new(
        IntPtr models,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string lang,
        int beam,
        int lowCpu,
        int filterPreset);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_session_push(IntPtr session, [In] float[] pcm, UIntPtr len);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr tinyasr_sdk_session_finish(IntPtr session);

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void tinyasr_sdk_session_free(IntPtr session);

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

internal sealed record LangEntry(string Code, string Pack, string Label)
{
    public override string ToString() => Label;
}

internal sealed record FilterEntry(int Preset, string Label)
{
    public override string ToString() => Label;
}

internal static class ModelDownloader
{
    private const string HubBase =
        "https://huggingface.co/TelegramMessenger/TinyASR/resolve/" +
        "7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/";

    private const string VadFile = "silero_vad.onnx";
    private const string ParaFile = "tinypar.tpar";

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromMinutes(10) };

    public static readonly LangEntry[] Languages =
    [
        new("vi", "vi", "Tiếng Việt (Vietnamese)"),
        new("en", "en-ru-uk", "English"),
        new("zh-Hans", "zh", "简体中文 (Chinese Simplified)"),
        new("zh-Hant", "zh", "繁體中文 (Chinese Traditional)"),
        new("ja", "ja", "日本語 (Japanese)"),
        new("ko", "ko", "한국어 (Korean)"),
        new("fr", "fr-de", "Français (French)"),
        new("de", "fr-de", "Deutsch (German)"),
        new("es", "en-es-it-pt", "Español (Spanish)"),
        new("ru", "en-ru-uk", "Русский (Russian)"),
        new("th", "th-lo", "ไทย (Thai)"),
        new("id", "id-ms", "Bahasa Indonesia"),
    ];

    public static string DefaultModelsDir()
    {
        string dir = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "TinyASR",
            "models");
        Directory.CreateDirectory(dir);
        return dir;
    }

    public static async Task<(string Asr, string Vad, string Para)> EnsurePackAsync(
        string modelsDir,
        string pack,
        Action<string, int> onProgress,
        CancellationToken ct)
    {
        string vad = await EnsureFileAsync(modelsDir, VadFile, onProgress, ct);
        string para = await EnsureFileAsync(modelsDir, ParaFile, onProgress, ct);
        string asr = await EnsureFileAsync(modelsDir, $"{pack}.tzf", onProgress, ct);
        return (asr, vad, para);
    }

    private static async Task<string> EnsureFileAsync(
        string modelsDir,
        string name,
        Action<string, int> onProgress,
        CancellationToken ct)
    {
        Directory.CreateDirectory(modelsDir);
        string target = Path.Combine(modelsDir, name);
        if (File.Exists(target) && new FileInfo(target).Length > 1024)
            return target;

        string tmpGz = target + ".gz.part";
        string tmpOut = target + ".part";
        string url = HubBase + name + ".gz";

        onProgress($"Đang tải {name}...", 0);
        try
        {
            using var resp = await Http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, ct);
            resp.EnsureSuccessStatusCode();
            long total = resp.Content.Headers.ContentLength ?? 0;

            await using (var src = await resp.Content.ReadAsStreamAsync(ct))
            await using (var dst = File.Create(tmpGz))
            {
                byte[] buf = new byte[65536];
                long loaded = 0;
                int lastPct = -1;
                int n;
                while ((n = await src.ReadAsync(buf, ct)) > 0)
                {
                    await dst.WriteAsync(buf.AsMemory(0, n), ct);
                    loaded += n;
                    if (total > 0)
                    {
                        int pct = (int)Math.Min(95, loaded * 95 / total);
                        if (pct != lastPct)
                        {
                            lastPct = pct;
                            onProgress($"Đang tải {name}... {pct}% ({loaded / 1048576.0:F1}/{total / 1048576.0:F1} MB)", pct);
                        }
                    }
                }
            }

            onProgress($"Đang giải nén {name}...", 97);
            await using (var gzIn = new GZipStream(File.OpenRead(tmpGz), CompressionMode.Decompress))
            await using (var outFs = File.Create(tmpOut))
            {
                await gzIn.CopyToAsync(outFs, ct);
            }

            File.Move(tmpOut, target, overwrite: true);
            onProgress($"Đã sẵn sàng {name}", 100);
            return target;
        }
        finally
        {
            try { if (File.Exists(tmpGz)) File.Delete(tmpGz); } catch { }
            try { if (File.Exists(tmpOut)) File.Delete(tmpOut); } catch { }
        }
    }
}

internal sealed record MicDeviceEntry(uint DeviceId, string Label)
{
    public override string ToString() => Label;
}

/// <summary>
/// Zero-dependency Windows microphone recorder (16 kHz, mono, 16-bit PCM -> float32)
/// using built-in winmm.dll waveIn API.
/// </summary>
internal sealed class WaveInRecorder : IDisposable
{
    public const uint WAVE_MAPPER = 0xFFFFFFFF;
    private const uint CALLBACK_FUNCTION = 0x00030000;
    private const uint WIM_DATA = 0x3C0;
    private const int BufferCount = 4;
    private const int SamplesPerBuffer = 2560; // 160ms @ 16kHz

    private delegate void WaveInProc(IntPtr hwi, uint uMsg, IntPtr dwInstance, IntPtr dwParam1, IntPtr dwParam2);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct WAVEINCAPSW
    {
        public ushort wMid;
        public ushort wPid;
        public uint vDriverVersion;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)]
        public string szPname;
        public uint dwFormats;
        public ushort wChannels;
        public ushort wReserved1;
    }

    [StructLayout(LayoutKind.Sequential, Pack = 1)]
    private struct WAVEFORMATEX
    {
        public ushort wFormatTag;
        public ushort nChannels;
        public uint nSamplesPerSec;
        public uint nAvgBytesPerSec;
        public ushort nBlockAlign;
        public ushort wBitsPerSample;
        public ushort cbSize;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct WAVEHDR
    {
        public IntPtr lpData;
        public uint dwBufferLength;
        public uint dwBytesRecorded;
        public IntPtr dwUser;
        public uint dwFlags;
        public uint dwLoops;
        public IntPtr lpNext;
        public IntPtr reserved;
    }

    [DllImport("winmm.dll")]
    private static extern uint waveInGetNumDevs();

    [DllImport("winmm.dll", CharSet = CharSet.Unicode)]
    private static extern uint waveInGetDevCapsW(UIntPtr uDeviceID, out WAVEINCAPSW pwic, uint cbwic);

    [DllImport("winmm.dll")]
    private static extern uint waveInOpen(out IntPtr phwi, uint uDeviceID, ref WAVEFORMATEX pwfx, WaveInProc dwCallback, IntPtr dwInstance, uint fdwOpen);

    [DllImport("winmm.dll")]
    private static extern uint waveInPrepareHeader(IntPtr hwi, IntPtr pwh, uint cbwh);

    [DllImport("winmm.dll")]
    private static extern uint waveInUnprepareHeader(IntPtr hwi, IntPtr pwh, uint cbwh);

    [DllImport("winmm.dll")]
    private static extern uint waveInAddBuffer(IntPtr hwi, IntPtr pwh, uint cbwh);

    [DllImport("winmm.dll")]
    private static extern uint waveInStart(IntPtr hwi);

    [DllImport("winmm.dll")]
    private static extern uint waveInStop(IntPtr hwi);

    [DllImport("winmm.dll")]
    private static extern uint waveInReset(IntPtr hwi);

    [DllImport("winmm.dll")]
    private static extern uint waveInClose(IntPtr hwi);

    public static List<MicDeviceEntry> GetInputDevices()
    {
        var list = new List<MicDeviceEntry> { new(WAVE_MAPPER, "Mặc định hệ thống") };
        try
        {
            uint count = waveInGetNumDevs();
            uint capsSize = (uint)Marshal.SizeOf<WAVEINCAPSW>();
            for (uint i = 0; i < count; i++)
            {
                if (waveInGetDevCapsW((UIntPtr)i, out var caps, capsSize) == 0)
                {
                    string name = string.IsNullOrWhiteSpace(caps.szPname) ? $"Micro #{i + 1}" : caps.szPname.Trim();
                    list.Add(new MicDeviceEntry(i, $"[{i}] {name}"));
                }
            }
        }
        catch { }
        return list;
    }

    private IntPtr _hWaveIn;
    private WaveInProc? _callback;
    private readonly IntPtr[] _hdrPtrs = new IntPtr[BufferCount];
    private readonly IntPtr[] _dataPtrs = new IntPtr[BufferCount];
    private readonly BlockingCollection<int> _readyQueue = new();
    private volatile bool _stopping;
    private Thread? _pumpThread;

    public void Start(uint deviceId, Action<float[]> onSamples)
    {
        var fmt = new WAVEFORMATEX
        {
            wFormatTag = 1, // WAVE_FORMAT_PCM
            nChannels = 1,
            nSamplesPerSec = 16000,
            wBitsPerSample = 16,
            nBlockAlign = 2,
            nAvgBytesPerSec = 32000,
            cbSize = 0,
        };

        _callback = OnWaveInCallback;
        uint rc = waveInOpen(out _hWaveIn, deviceId, ref fmt, _callback, IntPtr.Zero, CALLBACK_FUNCTION);
        if (rc != 0)
            throw new InvalidOperationException($"Không thể mở micro (waveInOpen error {rc}).");

        int byteLen = SamplesPerBuffer * 2;
        int hdrSize = Marshal.SizeOf<WAVEHDR>();

        for (int i = 0; i < BufferCount; i++)
        {
            _dataPtrs[i] = Marshal.AllocHGlobal(byteLen);
            var hdr = new WAVEHDR
            {
                lpData = _dataPtrs[i],
                dwBufferLength = (uint)byteLen,
                dwUser = (IntPtr)i,
            };
            _hdrPtrs[i] = Marshal.AllocHGlobal(hdrSize);
            Marshal.StructureToPtr(hdr, _hdrPtrs[i], false);
            waveInPrepareHeader(_hWaveIn, _hdrPtrs[i], (uint)hdrSize);
            waveInAddBuffer(_hWaveIn, _hdrPtrs[i], (uint)hdrSize);
        }

        _stopping = false;
        _pumpThread = new Thread(() => PumpLoop(onSamples)) { IsBackground = true };
        _pumpThread.Start();

        rc = waveInStart(_hWaveIn);
        if (rc != 0)
            throw new InvalidOperationException($"Không thể bắt đầu ghi âm (waveInStart error {rc}).");
    }

    private void OnWaveInCallback(IntPtr hwi, uint uMsg, IntPtr dwInstance, IntPtr dwParam1, IntPtr dwParam2)
    {
        if (uMsg == WIM_DATA && !_stopping)
        {
            var hdr = Marshal.PtrToStructure<WAVEHDR>(dwParam1);
            if (hdr.dwBytesRecorded > 0)
            {
                try { _readyQueue.Add(hdr.dwUser.ToInt32()); } catch { }
            }
        }
    }

    private void PumpLoop(Action<float[]> onSamples)
    {
        int hdrSize = Marshal.SizeOf<WAVEHDR>();
        try
        {
            foreach (int idx in _readyQueue.GetConsumingEnumerable())
            {
                if (_stopping) break;
                var hdr = Marshal.PtrToStructure<WAVEHDR>(_hdrPtrs[idx]);
                int sampleCount = (int)(hdr.dwBytesRecorded / 2);
                if (sampleCount > 0)
                {
                    short[] raw = new short[sampleCount];
                    Marshal.Copy(hdr.lpData, raw, 0, sampleCount);
                    float[] pcm = new float[sampleCount];
                    for (int i = 0; i < sampleCount; i++)
                        pcm[i] = raw[i] / 32768f;
                    onSamples(pcm);
                }

                if (!_stopping && _hWaveIn != IntPtr.Zero)
                {
                    waveInAddBuffer(_hWaveIn, _hdrPtrs[idx], (uint)hdrSize);
                }
            }
        }
        catch { }
    }

    public void Dispose()
    {
        _stopping = true;
        _readyQueue.CompleteAdding();
        if (_hWaveIn != IntPtr.Zero)
        {
            waveInStop(_hWaveIn);
            waveInReset(_hWaveIn);
        }
        _pumpThread?.Join(1000);

        int hdrSize = Marshal.SizeOf<WAVEHDR>();
        for (int i = 0; i < BufferCount; i++)
        {
            if (_hdrPtrs[i] != IntPtr.Zero)
            {
                if (_hWaveIn != IntPtr.Zero)
                    waveInUnprepareHeader(_hWaveIn, _hdrPtrs[i], (uint)hdrSize);
                Marshal.FreeHGlobal(_hdrPtrs[i]);
                _hdrPtrs[i] = IntPtr.Zero;
            }
            if (_dataPtrs[i] != IntPtr.Zero)
            {
                Marshal.FreeHGlobal(_dataPtrs[i]);
                _dataPtrs[i] = IntPtr.Zero;
            }
        }

        if (_hWaveIn != IntPtr.Zero)
        {
            waveInClose(_hWaveIn);
            _hWaveIn = IntPtr.Zero;
        }
        _readyQueue.Dispose();
    }
}

internal sealed class MainForm : Form
{
    private readonly ComboBox _langCombo = new();
    private readonly ComboBox _filterCombo = new();
    private readonly ComboBox _micCombo = new();
    private readonly Button _refreshMicBtn = new();
    private readonly TextBox _asrPathBox = new();
    private readonly TextBox _vadPathBox = new();
    private readonly Label _statusLabel = new();
    private readonly ProgressBar _progressBar = new();
    private readonly Panel _meterPanel = new();
    private readonly Label _timerLabel = new();
    private readonly RichTextBox _transcriptBox = new();
    private readonly Button _recordBtn = new();
    private readonly Button _copyBtn = new();
    private readonly Button _clearBtn = new();
    private readonly System.Windows.Forms.Timer _uiTimer = new();

    private readonly object _sdkLock = new();
    private IntPtr _modelsPtr;
    private string _loadedKey = "";
    private IntPtr _sessionPtr;
    private WaveInRecorder? _recorder;
    private CancellationTokenSource? _cts;

    private readonly StringBuilder _committed = new();
    private string _partial = "";
    private bool _isRecording;
    private bool _isBusy;
    private float _currentRms;
    private DateTime _recordStart;

    public MainForm()
    {
        TinyAsrNative.RegisterResolver();

        Text = "TinyASR Realtime Demo (C# WinForms)";
        Width = 780;
        Height = 640;
        MinimumSize = new Size(640, 520);
        BackColor = Color.FromArgb(15, 23, 42);
        ForeColor = Color.FromArgb(248, 250, 252);
        Font = new Font("Segoe UI", 10f);

        BuildUi();

        _uiTimer.Interval = 500;
        _uiTimer.Tick += (_, _) =>
        {
            if (_isRecording)
            {
                var elapsed = DateTime.UtcNow - _recordStart;
                _timerLabel.Text = $"{(int)elapsed.TotalMinutes:00}:{elapsed.Seconds:00}";
            }
        };

        FormClosing += (_, _) => CleanupAll();
    }

    private void BuildUi()
    {
        var cardBg = Color.FromArgb(30, 41, 59);
        var inputBg = Color.FromArgb(11, 18, 32);
        var muted = Color.FromArgb(148, 163, 184);
        var accent = Color.FromArgb(56, 189, 248);

        var root = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            Padding = new Padding(18),
            RowCount = 5,
            ColumnCount = 1,
        };
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));

        // 1. Header
        var header = new Panel { Dock = DockStyle.Top, Height = 46 };
        var title = new Label
        {
            Text = "TinyASR Realtime Demo",
            Font = new Font("Segoe UI", 17f, FontStyle.Bold),
            AutoSize = true,
            Location = new Point(0, 0),
        };
        string verText = "C# WinForms";
        try { verText = $"C# WinForms • SDK v{TinyAsrNative.tinyasr_sdk_version()}"; }
        catch { verText = "C# WinForms • Chưa tìm thấy tinyasr_sdk.dll"; }
        var subtitle = new Label
        {
            Text = verText,
            ForeColor = muted,
            Font = new Font("Segoe UI", 9.5f),
            AutoSize = true,
            Location = new Point(2, 28),
        };
        header.Controls.Add(title);
        header.Controls.Add(subtitle);
        root.Controls.Add(header, 0, 0);

        // 2. Controls Card
        var ctrlCard = new Panel
        {
            Dock = DockStyle.Top,
            BackColor = cardBg,
            Padding = new Padding(14),
            Height = 184,
            Margin = new Padding(0, 8, 0, 10),
        };

        var lblLang = new Label { Text = "Ngôn ngữ:", ForeColor = muted, Location = new Point(14, 14), AutoSize = true };
        _langCombo.Location = new Point(92, 11);
        _langCombo.Width = 230;
        _langCombo.DropDownStyle = ComboBoxStyle.DropDownList;
        _langCombo.BackColor = inputBg;
        _langCombo.ForeColor = ForeColor;
        _langCombo.Items.AddRange(ModelDownloader.Languages);
        _langCombo.SelectedIndex = 0;

        var lblFilter = new Label { Text = "Bộ lọc:", ForeColor = muted, Location = new Point(340, 14), AutoSize = true };
        _filterCombo.Location = new Point(396, 11);
        _filterCombo.Width = 310;
        _filterCombo.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        _filterCombo.DropDownStyle = ComboBoxStyle.DropDownList;
        _filterCombo.BackColor = inputBg;
        _filterCombo.ForeColor = ForeColor;
        _filterCombo.Items.AddRange(new object[]
        {
            new FilterEntry(TinyAsrNative.FilterSpeech, "Speech (Khuyên dùng - lọc nhiễu + AGC)"),
            new FilterEntry(TinyAsrNative.FilterNoisy, "Noisy (Môi trường ồn)"),
            new FilterEntry(TinyAsrNative.FilterOff, "Off (Tắt lọc)"),
        });
        _filterCombo.SelectedIndex = 0;

        var lblMic = new Label { Text = "Micro đầu vào:", ForeColor = muted, Location = new Point(14, 50), AutoSize = true };
        _micCombo.Location = new Point(118, 47);
        _micCombo.Width = 544;
        _micCombo.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        _micCombo.DropDownStyle = ComboBoxStyle.DropDownList;
        _micCombo.BackColor = inputBg;
        _micCombo.ForeColor = ForeColor;

        _refreshMicBtn.Text = "↻";
        _refreshMicBtn.Location = new Point(668, 46);
        _refreshMicBtn.Size = new Size(38, 28);
        _refreshMicBtn.Anchor = AnchorStyles.Top | AnchorStyles.Right;
        _refreshMicBtn.FlatStyle = FlatStyle.Flat;
        _refreshMicBtn.BackColor = Color.FromArgb(51, 65, 85);
        _refreshMicBtn.ForeColor = ForeColor;
        _refreshMicBtn.Click += (_, _) => RefreshMicrophones();
        RefreshMicrophones();

        var lblLocal = new Label { Text = "Model cục bộ (tuỳ chọn):", ForeColor = muted, Font = new Font("Segoe UI", 9f), Location = new Point(14, 86), AutoSize = true };
        _asrPathBox.Location = new Point(168, 83);
        _asrPathBox.Width = 175;
        _asrPathBox.BackColor = inputBg;
        _asrPathBox.ForeColor = ForeColor;
        _asrPathBox.PlaceholderText = "Tự tải .tzf...";
        var btnAsr = new Button
        {
            Text = ".tzf",
            Location = new Point(348, 82),
            Size = new Size(48, 26),
            FlatStyle = FlatStyle.Flat,
            BackColor = Color.FromArgb(51, 65, 85),
            ForeColor = ForeColor,
        };
        btnAsr.Click += (_, _) => BrowseFile(_asrPathBox, "TinyASR Model (*.tzf)|*.tzf|All files (*.*)|*.*");

        _vadPathBox.Location = new Point(406, 83);
        _vadPathBox.Width = 235;
        _vadPathBox.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        _vadPathBox.BackColor = inputBg;
        _vadPathBox.ForeColor = ForeColor;
        _vadPathBox.PlaceholderText = "Tự tải silero_vad.onnx...";
        var btnVad = new Button
        {
            Text = "VAD",
            Location = new Point(648, 82),
            Size = new Size(58, 26),
            Anchor = AnchorStyles.Top | AnchorStyles.Right,
            FlatStyle = FlatStyle.Flat,
            BackColor = Color.FromArgb(51, 65, 85),
            ForeColor = ForeColor,
        };
        btnVad.Click += (_, _) => BrowseFile(_vadPathBox, "ONNX VAD (*.onnx)|*.onnx|All files (*.*)|*.*");

        _statusLabel.Text = "Sẵn sàng. Nhấn 'Bắt đầu ghi âm' (tự tải model nếu để trống).";
        _statusLabel.ForeColor = accent;
        _statusLabel.Location = new Point(14, 120);
        _statusLabel.Size = new Size(690, 22);
        _statusLabel.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;

        _progressBar.Location = new Point(14, 150);
        _progressBar.Size = new Size(690, 14);
        _progressBar.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        _progressBar.Visible = false;

        ctrlCard.Controls.AddRange(new Control[]
        {
            lblLang, _langCombo, lblFilter, _filterCombo,
            lblMic, _micCombo, _refreshMicBtn,
            lblLocal, _asrPathBox, btnAsr, _vadPathBox, btnVad,
            _statusLabel, _progressBar
        });
        root.Controls.Add(ctrlCard, 0, 1);

        // 3. Audio Level Meter Card
        var meterCard = new Panel
        {
            Dock = DockStyle.Top,
            BackColor = cardBg,
            Height = 44,
            Margin = new Padding(0, 0, 0, 10),
        };
        var lblMeter = new Label { Text = "Âm lượng mic:", ForeColor = muted, Location = new Point(14, 12), AutoSize = true };
        _meterPanel.Location = new Point(118, 15);
        _meterPanel.Size = new Size(515, 14);
        _meterPanel.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        _meterPanel.BackColor = inputBg;
        _meterPanel.Paint += (_, e) =>
        {
            int w = (int)(_meterPanel.Width * Math.Min(1f, _currentRms * 4.5f));
            if (w <= 0) return;
            Color barColor = _currentRms < 0.15f
                ? Color.FromArgb(34, 197, 94)
                : (_currentRms < 0.30f ? Color.FromArgb(245, 158, 11) : Color.FromArgb(239, 68, 68));
            using var br = new SolidBrush(barColor);
            e.Graphics.FillRectangle(br, 0, 0, w, _meterPanel.Height);
        };
        _timerLabel.Text = "00:00";
        _timerLabel.Font = new Font("Consolas", 11f, FontStyle.Bold);
        _timerLabel.Location = new Point(645, 12);
        _timerLabel.Size = new Size(65, 22);
        _timerLabel.TextAlign = ContentAlignment.MiddleRight;
        _timerLabel.Anchor = AnchorStyles.Top | AnchorStyles.Right;

        meterCard.Controls.AddRange(new Control[] { lblMeter, _meterPanel, _timerLabel });
        root.Controls.Add(meterCard, 0, 2);

        // 4. Transcript Box
        _transcriptBox.Dock = DockStyle.Fill;
        _transcriptBox.BackColor = inputBg;
        _transcriptBox.ForeColor = ForeColor;
        _transcriptBox.Font = new Font("Segoe UI", 13f);
        _transcriptBox.BorderStyle = BorderStyle.FixedSingle;
        _transcriptBox.ReadOnly = true;
        _transcriptBox.Margin = new Padding(0, 0, 0, 12);
        RenderTranscript();
        root.Controls.Add(_transcriptBox, 0, 3);

        // 5. Action Buttons
        var actions = new TableLayoutPanel
        {
            Dock = DockStyle.Bottom,
            Height = 52,
            ColumnCount = 3,
            RowCount = 1,
        };
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 60));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 22));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 18));

        _recordBtn.Text = "Bắt đầu ghi âm";
        _recordBtn.Dock = DockStyle.Fill;
        _recordBtn.BackColor = Color.FromArgb(59, 130, 246);
        _recordBtn.ForeColor = Color.White;
        _recordBtn.Font = new Font("Segoe UI", 11.5f, FontStyle.Bold);
        _recordBtn.FlatStyle = FlatStyle.Flat;
        _recordBtn.FlatAppearance.BorderSize = 0;
        _recordBtn.Margin = new Padding(0, 0, 10, 0);
        _recordBtn.Click += async (_, _) => await ToggleRecordingAsync();

        _copyBtn.Text = "Sao chép";
        _copyBtn.Dock = DockStyle.Fill;
        _copyBtn.BackColor = cardBg;
        _copyBtn.ForeColor = ForeColor;
        _copyBtn.FlatStyle = FlatStyle.Flat;
        _copyBtn.Margin = new Padding(0, 0, 10, 0);
        _copyBtn.Click += (_, _) =>
        {
            string txt = _committed.ToString().Trim();
            if (!string.IsNullOrEmpty(txt))
            {
                Clipboard.SetText(txt);
                SetStatus("Đã sao chép văn bản vào clipboard.", Color.FromArgb(34, 197, 94));
            }
        };

        _clearBtn.Text = "Xoá";
        _clearBtn.Dock = DockStyle.Fill;
        _clearBtn.BackColor = cardBg;
        _clearBtn.ForeColor = muted;
        _clearBtn.FlatStyle = FlatStyle.Flat;
        _clearBtn.Click += (_, _) =>
        {
            _committed.Clear();
            _partial = "";
            _timerLabel.Text = "00:00";
            RenderTranscript();
        };

        actions.Controls.Add(_recordBtn, 0, 0);
        actions.Controls.Add(_copyBtn, 1, 0);
        actions.Controls.Add(_clearBtn, 2, 0);
        root.Controls.Add(actions, 0, 4);

        Controls.Add(root);
    }

    private static void BrowseFile(TextBox target, string filter)
    {
        using var dlg = new OpenFileDialog { Filter = filter };
        if (dlg.ShowDialog() == DialogResult.OK)
            target.Text = dlg.FileName;
    }

    private void RefreshMicrophones()
    {
        uint? prevId = (_micCombo.SelectedItem as MicDeviceEntry)?.DeviceId;
        var devices = WaveInRecorder.GetInputDevices();
        _micCombo.Items.Clear();
        foreach (var d in devices) _micCombo.Items.Add(d);
        int idx = prevId.HasValue ? devices.FindIndex(d => d.DeviceId == prevId.Value) : 0;
        _micCombo.SelectedIndex = idx >= 0 ? idx : 0;
    }

    private void SetStatus(string msg, Color? color = null)
    {
        if (InvokeRequired) { BeginInvoke(() => SetStatus(msg, color)); return; }
        _statusLabel.Text = msg;
        if (color.HasValue) _statusLabel.ForeColor = color.Value;
    }

    private void SetProgress(int? pct)
    {
        if (InvokeRequired) { BeginInvoke(() => SetProgress(pct)); return; }
        if (pct.HasValue)
        {
            _progressBar.Visible = true;
            _progressBar.Value = Math.Clamp(pct.Value, 0, 100);
        }
        else
        {
            _progressBar.Visible = false;
        }
    }

    private async Task ToggleRecordingAsync()
    {
        if (_isRecording)
        {
            await StopRecordingAsync();
        }
        else
        {
            await StartRecordingAsync();
        }
    }

    private async Task StartRecordingAsync()
    {
        if (_isBusy) return;
        _isBusy = true;
        _recordBtn.Enabled = false;
        _langCombo.Enabled = false;
        _filterCombo.Enabled = false;
        _micCombo.Enabled = false;
        _refreshMicBtn.Enabled = false;
        _recordBtn.Text = "Đang chuẩn bị...";

        var langEntry = (LangEntry)_langCombo.SelectedItem!;
        var filterEntry = (FilterEntry)_filterCombo.SelectedItem!;
        uint selectedMicId = (_micCombo.SelectedItem as MicDeviceEntry)?.DeviceId ?? WaveInRecorder.WAVE_MAPPER;
        string customAsr = _asrPathBox.Text.Trim();
        string customVad = _vadPathBox.Text.Trim();
        _cts = new CancellationTokenSource();

        try
        {
            string asrPath, vadPath, paraPath = "";
            if (!string.IsNullOrEmpty(customAsr) && !string.IsNullOrEmpty(customVad))
            {
                asrPath = customAsr;
                vadPath = customVad;
            }
            else
            {
                (asrPath, vadPath, paraPath) = await ModelDownloader.EnsurePackAsync(
                    ModelDownloader.DefaultModelsDir(),
                    langEntry.Pack,
                    (msg, pct) => { SetStatus(msg, Color.FromArgb(56, 189, 248)); SetProgress(pct); },
                    _cts.Token);
            }

            SetStatus("Đang nạp mô hình vào bộ nhớ...", Color.FromArgb(56, 189, 248));
            SetProgress(98);

            await Task.Run(() =>
            {
                lock (_sdkLock)
                {
                    string key = $"{Path.GetFullPath(asrPath)}|{Path.GetFullPath(vadPath)}|{paraPath}";
                    if (_modelsPtr == IntPtr.Zero || _loadedKey != key)
                    {
                        FreeSessionLocked();
                        if (_modelsPtr != IntPtr.Zero)
                        {
                            TinyAsrNative.tinyasr_sdk_free(_modelsPtr);
                            _modelsPtr = IntPtr.Zero;
                        }
                        _modelsPtr = TinyAsrNative.tinyasr_sdk_load(asrPath, vadPath, paraPath, 4);
                        if (_modelsPtr == IntPtr.Zero)
                            throw new InvalidOperationException(TinyAsrNative.ReadAndFree(TinyAsrNative.tinyasr_sdk_last_error()));
                        _loadedKey = key;
                    }

                    string langsStr = TinyAsrNative.ReadAndFree(TinyAsrNative.tinyasr_sdk_langs(_modelsPtr));
                    string[] langs = langsStr.Split(',', StringSplitOptions.RemoveEmptyEntries);
                    string chosenLang = langs.Length == 0 || langs.Contains(langEntry.Code) ? langEntry.Code : langs[0];

                    FreeSessionLocked();
                    _sessionPtr = TinyAsrNative.tinyasr_sdk_session_new(_modelsPtr, chosenLang, 4, 0, filterEntry.Preset);
                    if (_sessionPtr == IntPtr.Zero)
                        throw new InvalidOperationException(TinyAsrNative.ReadAndFree(TinyAsrNative.tinyasr_sdk_last_error()));
                }
            }, _cts.Token);

            SetProgress(null);

            _recorder = new WaveInRecorder();
            _recorder.Start(selectedMicId, OnAudioChunk);

            _isRecording = true;
            _recordStart = DateTime.UtcNow;
            _uiTimer.Start();
            _recordBtn.Text = "Dừng ghi âm";
            _recordBtn.BackColor = Color.FromArgb(239, 68, 68);
            SetStatus($"Đang lắng nghe ({langEntry.Label})... Hãy nói vào micro.", Color.FromArgb(34, 197, 94));
        }
        catch (Exception ex)
        {
            SetProgress(null);
            SetStatus($"Lỗi: {ex.Message}", Color.FromArgb(239, 68, 68));
            _langCombo.Enabled = true;
            _filterCombo.Enabled = true;
            _micCombo.Enabled = true;
            _refreshMicBtn.Enabled = true;
            _recordBtn.Text = "Bắt đầu ghi âm";
            _recordBtn.BackColor = Color.FromArgb(59, 130, 246);
        }
        finally
        {
            _isBusy = false;
            _recordBtn.Enabled = true;
        }
    }

    private void OnAudioChunk(float[] pcm)
    {
        // Update audio level meter
        double sum = 0;
        for (int i = 0; i < pcm.Length; i += 4) sum += pcm[i] * pcm[i];
        _currentRms = (float)Math.Sqrt(sum / Math.Max(1, pcm.Length / 4));
        BeginInvoke(() => _meterPanel.Invalidate());

        string json;
        lock (_sdkLock)
        {
            if (_sessionPtr == IntPtr.Zero) return;
            json = TinyAsrNative.ReadAndFree(
                TinyAsrNative.tinyasr_sdk_session_push(_sessionPtr, pcm, (UIntPtr)pcm.Length));
        }
        ApplyEventsJson(json);
    }

    private async Task StopRecordingAsync()
    {
        if (!_isRecording) return;
        _isRecording = false;
        _recordBtn.Enabled = false;
        _recordBtn.Text = "Đang chốt kết quả...";
        _uiTimer.Stop();

        await Task.Run(() =>
        {
            _recorder?.Dispose();
            _recorder = null;

            string finalJson = "[]";
            lock (_sdkLock)
            {
                if (_sessionPtr != IntPtr.Zero)
                {
                    finalJson = TinyAsrNative.ReadAndFree(TinyAsrNative.tinyasr_sdk_session_finish(_sessionPtr));
                    FreeSessionLocked();
                }
            }
            ApplyEventsJson(finalJson);
        });

        _currentRms = 0;
        _meterPanel.Invalidate();
        _partial = "";
        RenderTranscript();
        _recordBtn.Text = "Bắt đầu ghi âm";
        _recordBtn.BackColor = Color.FromArgb(59, 130, 246);
        _recordBtn.Enabled = true;
        _langCombo.Enabled = true;
        _filterCombo.Enabled = true;
        _micCombo.Enabled = true;
        _refreshMicBtn.Enabled = true;
        SetStatus("Đã dừng ghi âm. Nhấn nút để ghi âm tiếp.", Color.FromArgb(56, 189, 248));
    }

    private void ApplyEventsJson(string json)
    {
        if (string.IsNullOrWhiteSpace(json) || json == "[]") return;
        try
        {
            using var doc = JsonDocument.Parse(json);
            bool changed = false;
            foreach (var ev in doc.RootElement.EnumerateArray())
            {
                string type = ev.GetProperty("type").GetString() ?? "";
                if (type == "commit")
                {
                    AppendWords(_committed, ev.GetProperty("words"));
                    _partial = "";
                    changed = true;
                }
                else if (type == "replace")
                {
                    _committed.Clear();
                    AppendWords(_committed, ev.GetProperty("words"));
                    _partial = "";
                    changed = true;
                }
                else if (type == "partial")
                {
                    var sb = new StringBuilder();
                    AppendWords(sb, ev.GetProperty("open"));
                    AppendWords(sb, ev.GetProperty("tail"));
                    _partial = sb.ToString();
                    changed = true;
                }
            }
            if (changed) BeginInvoke(RenderTranscript);
        }
        catch { }
    }

    private static void AppendWords(StringBuilder sb, JsonElement words)
    {
        if (words.ValueKind != JsonValueKind.Array) return;
        foreach (var w in words.EnumerateArray())
        {
            string text = w.GetProperty("text").GetString() ?? "";
            if (text.Length == 0) continue;
            bool join = w.TryGetProperty("join", out var j) && j.GetBoolean();
            if (!join && sb.Length > 0 && sb[^1] != ' ' && sb[^1] != '\n')
                sb.Append(' ');
            sb.Append(text);
        }
    }

    private void RenderTranscript()
    {
        _transcriptBox.Clear();
        if (_committed.Length == 0 && string.IsNullOrEmpty(_partial))
        {
            _transcriptBox.SelectionColor = Color.FromArgb(100, 116, 139);
            _transcriptBox.SelectionFont = new Font("Segoe UI", 12f, FontStyle.Italic);
            _transcriptBox.AppendText("Nội dung giọng nói sẽ hiển thị tại đây theo thời gian thực...");
            return;
        }

        if (_committed.Length > 0)
        {
            _transcriptBox.SelectionColor = Color.FromArgb(248, 250, 252);
            _transcriptBox.SelectionFont = new Font("Segoe UI", 13f, FontStyle.Regular);
            _transcriptBox.AppendText(_committed.ToString());
        }

        if (!string.IsNullOrEmpty(_partial))
        {
            if (_committed.Length > 0 && _committed[^1] != ' ' && _committed[^1] != '\n')
                _transcriptBox.AppendText(" ");
            _transcriptBox.SelectionColor = Color.FromArgb(56, 189, 248);
            _transcriptBox.SelectionFont = new Font("Segoe UI", 13f, FontStyle.Italic);
            _transcriptBox.AppendText(_partial);
        }

        _transcriptBox.SelectionStart = _transcriptBox.TextLength;
        _transcriptBox.ScrollToCaret();
    }

    private void FreeSessionLocked()
    {
        if (_sessionPtr != IntPtr.Zero)
        {
            TinyAsrNative.tinyasr_sdk_session_free(_sessionPtr);
            _sessionPtr = IntPtr.Zero;
        }
    }

    private void CleanupAll()
    {
        _cts?.Cancel();
        _recorder?.Dispose();
        _recorder = null;
        lock (_sdkLock)
        {
            FreeSessionLocked();
            if (_modelsPtr != IntPtr.Zero)
            {
                TinyAsrNative.tinyasr_sdk_free(_modelsPtr);
                _modelsPtr = IntPtr.Zero;
            }
        }
    }
}

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new MainForm());
    }
}
