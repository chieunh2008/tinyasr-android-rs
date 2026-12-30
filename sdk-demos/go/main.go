package main

/*
#cgo CFLAGS: -I../../rust/tinyasr-sdk/include
#cgo LDFLAGS: -L../../rust/target/release -ltinyasr_sdk -Wl,-rpath,../../rust/target/release -lm
#include <stdlib.h>
#include "tinyasr_sdk.h"
*/
import "C"

import (
	"fmt"
	"math"
	"os"
	"unsafe"
)

func rms(buf []float32) float64 {
	var sum float64
	for _, v := range buf {
		sum += float64(v) * float64(v)
	}
	return math.Sqrt(sum / float64(len(buf)))
}

func main() {
	fmt.Printf("[Go Demo] TinyASR SDK version: %d\n", uint32(C.tinyasr_sdk_version()))

	// 1. Demo input audio filter (DC offset + 20 Hz rumble)
	const n = 8000
	pcm := make([]float32, n)
	for i := range pcm {
		pcm[i] = float32(0.30 + 0.20*math.Sin(2.0*math.Pi*20.0*float64(i)/16000.0))
	}
	before := rms(pcm[4000:])

	flt := C.tinyasr_filter_new(16000.0, C.TINYASR_FILTER_SPEECH)
	C.tinyasr_filter_process(flt, (*C.float)(unsafe.Pointer(&pcm[0])), C.size_t(n))
	after := rms(pcm[4000:])
	C.tinyasr_filter_free(flt)

	fmt.Printf("[Go Demo] Rumble+DC filter RMS: %.4f -> %.4f\n", before, after)

	// 2. Optional model loading
	if len(os.Args) >= 3 {
		asr := C.CString(os.Args[1])
		vad := C.CString(os.Args[2])
		empty := C.CString("")
		defer C.free(unsafe.Pointer(asr))
		defer C.free(unsafe.Pointer(vad))
		defer C.free(unsafe.Pointer(empty))

		m := C.tinyasr_sdk_load(asr, vad, empty, 4)
		if m == nil {
			errPtr := C.tinyasr_sdk_last_error()
			fmt.Fprintf(os.Stderr, "Load failed: %s\n", C.GoString(errPtr))
			C.tinyasr_sdk_string_free(errPtr)
			os.Exit(1)
		}
		langsPtr := C.tinyasr_sdk_langs(m)
		fmt.Printf("[Go Demo] Loaded model languages: %s\n", C.GoString(langsPtr))
		C.tinyasr_sdk_string_free(langsPtr)
		C.tinyasr_sdk_free(m)
	} else {
		fmt.Println("[Go Demo] Pass <model.tzf> <silero_vad.onnx> to also test model loading.")
	}
}
