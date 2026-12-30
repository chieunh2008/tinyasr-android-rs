#ifndef TINYASR_SDK_H
#define TINYASR_SDK_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#if defined(_WIN32) || defined(__CYGWIN__)
#  define TINYASR_API __declspec(dllimport)
#else
#  define TINYASR_API
#endif

typedef struct TinyAsrModels TinyAsrModels;
typedef struct TinyAsrSession TinyAsrSession;
typedef struct TinyAsrFile TinyAsrFile;
typedef struct TinyAsrLid TinyAsrLid;
typedef struct AudioFilter AudioFilter;

/* Input audio filter presets */
enum {
    TINYASR_FILTER_OFF    = 0, /* Pass-through */
    TINYASR_FILTER_SPEECH = 1, /* DC removal + HPF 80 Hz + LPF 7500 Hz + gate -48 dB + AGC */
    TINYASR_FILTER_NOISY  = 2  /* DC removal + HPF 120 Hz + LPF 7000 Hz + gate -38 dB + AGC */
};

/* General */
TINYASR_API uint32_t tinyasr_sdk_version(void);
TINYASR_API char *tinyasr_sdk_last_error(void);
TINYASR_API void tinyasr_sdk_string_free(char *s);

/* Standalone real-time input audio filter (float32 mono PCM in [-1, 1]) */
TINYASR_API AudioFilter *tinyasr_filter_new(float sample_rate, int preset);
TINYASR_API AudioFilter *tinyasr_filter_new_custom(
    float sample_rate,
    float hpf_hz,
    float lpf_hz,
    float gate_db,
    int agc_enabled,
    float target_rms,
    float max_gain
);
TINYASR_API void tinyasr_filter_process(AudioFilter *filter, float *pcm, size_t len);
TINYASR_API void tinyasr_filter_reset(AudioFilter *filter);
TINYASR_API void tinyasr_filter_free(AudioFilter *filter);

/* Models */
TINYASR_API TinyAsrModels *tinyasr_sdk_load(
    const char *asr_path,
    const char *vad_path,
    const char *para_path, /* optional: NULL or "" to skip */
    int threads
);
TINYASR_API char *tinyasr_sdk_langs(const TinyAsrModels *models);
TINYASR_API void tinyasr_sdk_free(TinyAsrModels *models);

/* Streaming session (16 kHz mono float32 PCM) */
TINYASR_API TinyAsrSession *tinyasr_sdk_session_new(
    const TinyAsrModels *models,
    const char *lang,
    int beam,
    int low_cpu,
    int filter_preset
);
TINYASR_API char *tinyasr_sdk_session_push(TinyAsrSession *session, const float *pcm, size_t len);
TINYASR_API char *tinyasr_sdk_session_finish(TinyAsrSession *session);
TINYASR_API void tinyasr_sdk_session_free(TinyAsrSession *session);

/* Full-context file transcription (16 kHz mono float32 PCM) */
TINYASR_API TinyAsrFile *tinyasr_sdk_file_new(
    const TinyAsrModels *models,
    const char *lang,
    int beam,
    int filter_preset
);
TINYASR_API void tinyasr_sdk_file_push(TinyAsrFile *file, const float *pcm, size_t len);
TINYASR_API void tinyasr_sdk_file_finish(TinyAsrFile *file);
TINYASR_API char *tinyasr_sdk_file_next(TinyAsrFile *file);
TINYASR_API void tinyasr_sdk_file_free(TinyAsrFile *file);

/* Language identification (tinylid) */
TINYASR_API TinyAsrLid *tinyasr_sdk_lid_load(const char *lid_path, const char *vad_path, int threads);
TINYASR_API char *tinyasr_sdk_lid_detect(
    const TinyAsrLid *lid,
    const float *pcm,
    size_t len,
    const char *candidates
);
TINYASR_API void tinyasr_sdk_lid_free(TinyAsrLid *lid);

#ifdef __cplusplus
}
#endif

#endif /* TINYASR_SDK_H */
