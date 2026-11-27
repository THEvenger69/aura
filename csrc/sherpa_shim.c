#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "sherpa-onnx/c-api/c-api.h"

void *aura_vad_create(
    const char *silero_model_path,
    float threshold,
    float min_silence_duration,
    float min_speech_duration
) {
    if (!silero_model_path) {
        return NULL;
    }
    SherpaOnnxVadModelConfig cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.silero_vad.model = silero_model_path;
    cfg.silero_vad.threshold = threshold;
    cfg.silero_vad.min_silence_duration = min_silence_duration;
    cfg.silero_vad.min_speech_duration = min_speech_duration;
    cfg.silero_vad.window_size = 512;
    cfg.silero_vad.max_speech_duration = 18.0f; // Auto-split long speech < 20s per Parakeet best practice
    cfg.sample_rate = 16000;
    cfg.num_threads = 1;
    cfg.provider = "cpu";
    cfg.debug = 0;

    return (void *)SherpaOnnxCreateVoiceActivityDetector(&cfg, 60.0f);
}

int32_t aura_vad_accept(void *vad_ptr, const float *samples, int32_t n) {
    if (!vad_ptr || !samples || n <= 0) {
        return 0;
    }
    const SherpaOnnxVoiceActivityDetector *vad =
        (const SherpaOnnxVoiceActivityDetector *)vad_ptr;

    SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad, samples, n);
    int32_t is_speech = SherpaOnnxVoiceActivityDetectorDetected(vad) ? 1 : 0;
    int32_t segment_ready = (SherpaOnnxVoiceActivityDetectorEmpty(vad) == 0) ? 2 : 0;
    return is_speech | segment_ready;
}

int32_t aura_vad_flush(void *vad_ptr) {
    if (!vad_ptr) {
        return 0;
    }
    const SherpaOnnxVoiceActivityDetector *vad =
        (const SherpaOnnxVoiceActivityDetector *)vad_ptr;
    SherpaOnnxVoiceActivityDetectorFlush(vad);
    return (SherpaOnnxVoiceActivityDetectorEmpty(vad) == 0) ? 1 : 0;
}

int32_t aura_vad_peek_len(void *vad_ptr) {
    if (!vad_ptr) {
        return 0;
    }
    const SherpaOnnxVoiceActivityDetector *vad =
        (const SherpaOnnxVoiceActivityDetector *)vad_ptr;
    if (SherpaOnnxVoiceActivityDetectorEmpty(vad) != 0) {
        return 0;
    }
    const SherpaOnnxSpeechSegment *seg = SherpaOnnxVoiceActivityDetectorFront(vad);
    if (!seg) {
        return 0;
    }
    int32_t n = seg->n;
    SherpaOnnxDestroySpeechSegment(seg);
    return n;
}

int32_t aura_vad_take_segment(void *vad_ptr, float *dst, int32_t max_n) {
    if (!vad_ptr || !dst || max_n <= 0) {
        return 0;
    }
    const SherpaOnnxVoiceActivityDetector *vad =
        (const SherpaOnnxVoiceActivityDetector *)vad_ptr;
    if (SherpaOnnxVoiceActivityDetectorEmpty(vad) != 0) {
        return 0;
    }
    const SherpaOnnxSpeechSegment *seg = SherpaOnnxVoiceActivityDetectorFront(vad);
    if (!seg) {
        return 0;
    }
    int32_t to_copy = seg->n < max_n ? seg->n : max_n;
    if (to_copy > 0 && seg->samples) {
        memcpy(dst, seg->samples, (size_t)to_copy * sizeof(float));
    }
    SherpaOnnxDestroySpeechSegment(seg);
    SherpaOnnxVoiceActivityDetectorPop(vad);
    return to_copy;
}

void aura_vad_destroy(void *vad_ptr) {
    if (vad_ptr) {
        SherpaOnnxDestroyVoiceActivityDetector(
            (const SherpaOnnxVoiceActivityDetector *)vad_ptr
        );
    }
}

void *aura_asr_create_parakeet(
    const char *encoder_path,
    const char *decoder_path,
    const char *joiner_path,
    const char *tokens_path,
    int32_t num_threads
) {
    if (!encoder_path || !decoder_path || !joiner_path || !tokens_path) {
        return NULL;
    }
    SherpaOnnxOfflineRecognizerConfig cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.feat_config.sample_rate = 16000;
    cfg.feat_config.feature_dim = 80;

    cfg.model_config.transducer.encoder = encoder_path;
    cfg.model_config.transducer.decoder = decoder_path;
    cfg.model_config.transducer.joiner = joiner_path;
    cfg.model_config.tokens = tokens_path;
    cfg.model_config.num_threads = num_threads > 0 ? num_threads : 4;
    cfg.model_config.debug = 0;
    cfg.model_config.provider = "cpu";
    cfg.model_config.model_type = "nemo_transducer";

    cfg.decoding_method = "greedy_search";

    return (void *)SherpaOnnxCreateOfflineRecognizer(&cfg);
}

int32_t aura_asr_transcribe(
    void *rec_ptr,
    const float *samples,
    int32_t n,
    char *out_buf,
    int32_t out_cap
) {
    if (!rec_ptr || !samples || n <= 0 || !out_buf || out_cap <= 1) {
        return -1;
    }
    out_buf[0] = '\0';

    const SherpaOnnxOfflineRecognizer *rec =
        (const SherpaOnnxOfflineRecognizer *)rec_ptr;
    const SherpaOnnxOfflineStream *stream = SherpaOnnxCreateOfflineStream(rec);
    if (!stream) {
        return -1;
    }

    SherpaOnnxAcceptWaveformOffline(stream, 16000, samples, n);
    SherpaOnnxDecodeOfflineStream(rec, stream);

    const SherpaOnnxOfflineRecognizerResult *res =
        SherpaOnnxGetOfflineStreamResult(stream);

    int32_t written = 0;
    if (res && res->text) {
        strncpy(out_buf, res->text, (size_t)(out_cap - 1));
        out_buf[out_cap - 1] = '\0';
        written = (int32_t)strlen(out_buf);
    }

    if (res) {
        SherpaOnnxDestroyOfflineRecognizerResult(res);
    }
    SherpaOnnxDestroyOfflineStream(stream);
    return written;
}

void aura_asr_destroy(void *rec_ptr) {
    if (rec_ptr) {
        SherpaOnnxDestroyOfflineRecognizer(
            (const SherpaOnnxOfflineRecognizer *)rec_ptr
        );
    }
}

typedef struct AuraKwsHandle {
    const SherpaOnnxKeywordSpotter *spotter;
    const SherpaOnnxOnlineStream *stream;
} AuraKwsHandle;

void *aura_kws_create(
    const char *encoder_path,
    const char *decoder_path,
    const char *joiner_path,
    const char *tokens_path,
    const char *keywords_buf,
    float keywords_score,
    float keywords_threshold
) {
    if (!encoder_path || !decoder_path || !joiner_path || !tokens_path || !keywords_buf) {
        return NULL;
    }
    SherpaOnnxKeywordSpotterConfig cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.feat_config.sample_rate = 16000;
    cfg.feat_config.feature_dim = 80;

    cfg.model_config.transducer.encoder = encoder_path;
    cfg.model_config.transducer.decoder = decoder_path;
    cfg.model_config.transducer.joiner = joiner_path;
    cfg.model_config.tokens = tokens_path;
    cfg.model_config.num_threads = 1;
    cfg.model_config.provider = "cpu";
    cfg.model_config.debug = 0;

    cfg.max_active_paths = 4;
    cfg.num_trailing_blanks = 1;
    cfg.keywords_score = keywords_score;
    cfg.keywords_threshold = keywords_threshold;
    cfg.keywords_buf = keywords_buf;
    cfg.keywords_buf_size = (int32_t)strlen(keywords_buf);

    const SherpaOnnxKeywordSpotter *spotter = SherpaOnnxCreateKeywordSpotter(&cfg);
    if (!spotter) {
        return NULL;
    }
    const SherpaOnnxOnlineStream *stream = SherpaOnnxCreateKeywordStream(spotter);
    if (!stream) {
        SherpaOnnxDestroyKeywordSpotter(spotter);
        return NULL;
    }

    AuraKwsHandle *h = (AuraKwsHandle *)malloc(sizeof(AuraKwsHandle));
    if (!h) {
        SherpaOnnxDestroyOnlineStream(stream);
        SherpaOnnxDestroyKeywordSpotter(spotter);
        return NULL;
    }
    h->spotter = spotter;
    h->stream = stream;
    return (void *)h;
}

int32_t aura_kws_feed(
    void *kws_ptr,
    const float *samples,
    int32_t n,
    char *out_buf,
    int32_t out_cap
) {
    if (!kws_ptr || !samples || n <= 0) {
        return 0;
    }
    AuraKwsHandle *h = (AuraKwsHandle *)kws_ptr;
    SherpaOnnxOnlineStreamAcceptWaveform(h->stream, 16000, samples, n);
    while (SherpaOnnxIsKeywordStreamReady(h->spotter, h->stream)) {
        SherpaOnnxDecodeKeywordStream(h->spotter, h->stream);
    }

    const SherpaOnnxKeywordResult *r = SherpaOnnxGetKeywordResult(h->spotter, h->stream);
    int32_t hit = 0;
    if (r && r->keyword && r->keyword[0] != '\0') {
        hit = 1;
        if (out_buf && out_cap > 1) {
            strncpy(out_buf, r->keyword, (size_t)(out_cap - 1));
            out_buf[out_cap - 1] = '\0';
        }
        SherpaOnnxResetKeywordStream(h->spotter, h->stream);
    }
    if (r) {
        SherpaOnnxDestroyKeywordResult(r);
    }
    return hit;
}

void aura_kws_reset(void *kws_ptr) {
    if (!kws_ptr) return;
    AuraKwsHandle *h = (AuraKwsHandle *)kws_ptr;
    SherpaOnnxResetKeywordStream(h->spotter, h->stream);
}

void aura_kws_destroy(void *kws_ptr) {
    if (!kws_ptr) return;
    AuraKwsHandle *h = (AuraKwsHandle *)kws_ptr;
    SherpaOnnxDestroyOnlineStream(h->stream);
    SherpaOnnxDestroyKeywordSpotter(h->spotter);
    free(h);
}
