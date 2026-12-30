#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#include "tinyasr_sdk.h"

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

static float calc_rms(const float *buf, size_t n) {
    double sum = 0.0;
    for (size_t i = 0; i < n; i++) sum += (double)buf[i] * (double)buf[i];
    return (float)sqrt(sum / (double)n);
}

int main(int argc, char **argv) {
    printf("[C Demo] TinyASR SDK version: %u\n", tinyasr_sdk_version());

    /* 1. Demo input audio filter: DC offset + 20 Hz rumble vs silence */
    const size_t n = 8000; /* 0.5 s @ 16 kHz */
    float *pcm = (float *)malloc(n * sizeof(float));
    for (size_t i = 0; i < n; i++) {
        float t = (float)i / 16000.0f;
        pcm[i] = 0.30f + 0.20f * sinf(2.0f * (float)M_PI * 20.0f * t); /* DC + rumble */
    }
    float before = calc_rms(pcm + 4000, 4000);

    AudioFilter *filter = tinyasr_filter_new(16000.0f, TINYASR_FILTER_SPEECH);
    tinyasr_filter_process(filter, pcm, n);
    float after = calc_rms(pcm + 4000, 4000);
    tinyasr_filter_free(filter);
    free(pcm);

    printf("[C Demo] Rumble+DC filter RMS: %.4f -> %.4f\n", before, after);

    /* 2. Optional: load models if paths are passed: demo <asr.tzf> <silero_vad.onnx> */
    if (argc >= 3) {
        TinyAsrModels *m = tinyasr_sdk_load(argv[1], argv[2], "", 4);
        if (!m) {
            char *err = tinyasr_sdk_last_error();
            fprintf(stderr, "Load failed: %s\n", err);
            tinyasr_sdk_string_free(err);
            return 1;
        }
        char *langs = tinyasr_sdk_langs(m);
        printf("[C Demo] Loaded model languages: %s\n", langs);
        tinyasr_sdk_string_free(langs);
        tinyasr_sdk_free(m);
    } else {
        printf("[C Demo] Pass <model.tzf> <silero_vad.onnx> to also test model loading.\n");
    }
    return 0;
}
