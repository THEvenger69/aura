use anyhow::{Result, bail};
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

unsafe extern "C" {
    fn aura_vad_create(
        silero_model_path: *const c_char,
        threshold: f32,
        min_silence_duration: f32,
        min_speech_duration: f32,
    ) -> *mut c_void;
    fn aura_vad_accept(vad_ptr: *mut c_void, samples: *const f32, n: i32) -> i32;
    fn aura_vad_flush(vad_ptr: *mut c_void) -> i32;
    fn aura_vad_peek_len(vad_ptr: *mut c_void) -> i32;
    fn aura_vad_take_segment(vad_ptr: *mut c_void, dst: *mut f32, max_n: i32) -> i32;
    fn aura_vad_destroy(vad_ptr: *mut c_void);

    fn aura_asr_create_parakeet(
        encoder_path: *const c_char,
        decoder_path: *const c_char,
        joiner_path: *const c_char,
        tokens_path: *const c_char,
        num_threads: i32,
    ) -> *mut c_void;
    fn aura_asr_transcribe(
        rec_ptr: *mut c_void,
        samples: *const f32,
        n: i32,
        out_buf: *mut c_char,
        out_cap: i32,
    ) -> i32;
    fn aura_asr_destroy(rec_ptr: *mut c_void);

    #[allow(dead_code)]
    fn aura_kws_create(
        encoder_path: *const c_char,
        decoder_path: *const c_char,
        joiner_path: *const c_char,
        tokens_path: *const c_char,
        keywords_buf: *const c_char,
        keywords_score: f32,
        keywords_threshold: f32,
    ) -> *mut c_void;
    #[allow(dead_code)]
    fn aura_kws_feed(
        kws_ptr: *mut c_void,
        samples: *const f32,
        n: i32,
        out_buf: *mut c_char,
        out_cap: i32,
    ) -> i32;
    #[allow(dead_code)]
    fn aura_kws_reset(kws_ptr: *mut c_void);
    #[allow(dead_code)]
    fn aura_kws_destroy(kws_ptr: *mut c_void);
}

pub struct SileroVad {
    ptr: *mut c_void,
}

unsafe impl Send for SileroVad {}

impl SileroVad {
    pub fn new(
        model_path: &Path,
        threshold: f32,
        min_silence_secs: f32,
        min_speech_secs: f32,
    ) -> Result<Self> {
        if !model_path.exists() {
            bail!("Modèle Silero VAD introuvable : {}", model_path.display());
        }
        let c_model = CString::new(model_path.to_string_lossy().as_bytes())?;
        let ptr = unsafe {
            aura_vad_create(
                c_model.as_ptr(),
                threshold,
                min_silence_secs,
                min_speech_secs,
            )
        };
        if ptr.is_null() {
            bail!("Échec d'initialisation de Silero VAD");
        }
        Ok(Self { ptr })
    }

    /// Feeds 16 kHz float samples (`[-1.0, 1.0]`). Returns `(is_speech_now, has_completed_segment)`.
    pub fn accept_waveform(&mut self, samples: &[f32]) -> (bool, bool) {
        if samples.is_empty() {
            return (false, false);
        }
        let flags = unsafe { aura_vad_accept(self.ptr, samples.as_ptr(), samples.len() as i32) };
        ((flags & 1) != 0, (flags & 2) != 0)
    }

    pub fn flush(&mut self) -> bool {
        let ready = unsafe { aura_vad_flush(self.ptr) };
        ready != 0
    }

    pub fn pop_all_segments(&mut self) -> Vec<Vec<f32>> {
        let mut out = Vec::new();
        loop {
            let n = unsafe { aura_vad_peek_len(self.ptr) };
            if n <= 0 {
                break;
            }
            let mut seg = vec![0.0_f32; n as usize];
            let copied =
                unsafe { aura_vad_take_segment(self.ptr, seg.as_mut_ptr(), n) };
            if copied > 0 {
                seg.truncate(copied as usize);
                out.push(seg);
            } else {
                break;
            }
        }
        out
    }
}

impl Drop for SileroVad {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { aura_vad_destroy(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

pub struct ParakeetRecognizer {
    ptr: *mut c_void,
}

unsafe impl Send for ParakeetRecognizer {}
unsafe impl Sync for ParakeetRecognizer {}

impl ParakeetRecognizer {
    pub fn new(model_dir: &Path, num_threads: usize) -> Result<Self> {
        let encoder = model_dir.join("encoder.int8.onnx");
        let decoder = model_dir.join("decoder.int8.onnx");
        let joiner = model_dir.join("joiner.int8.onnx");
        let tokens = model_dir.join("tokens.txt");

        for p in [&encoder, &decoder, &joiner, &tokens] {
            if !p.exists() {
                bail!("Fichier Parakeet manquant : {}", p.display());
            }
        }

        let c_enc = CString::new(encoder.to_string_lossy().as_bytes())?;
        let c_dec = CString::new(decoder.to_string_lossy().as_bytes())?;
        let c_join = CString::new(joiner.to_string_lossy().as_bytes())?;
        let c_tok = CString::new(tokens.to_string_lossy().as_bytes())?;

        let ptr = unsafe {
            aura_asr_create_parakeet(
                c_enc.as_ptr(),
                c_dec.as_ptr(),
                c_join.as_ptr(),
                c_tok.as_ptr(),
                num_threads.clamp(1, 8) as i32,
            )
        };
        if ptr.is_null() {
            bail!(
                "Impossible de charger Parakeet TDT 0.6B v3 depuis {}",
                model_dir.display()
            );
        }
        Ok(Self { ptr })
    }

    pub fn transcribe_samples(&self, samples: &[f32]) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let mut buf = vec![0_u8; 16384];
        let rc = unsafe {
            aura_asr_transcribe(
                self.ptr,
                samples.as_ptr(),
                samples.len() as i32,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as i32,
            )
        };
        if rc < 0 {
            bail!("Erreur de décodage Parakeet TDT");
        }
        let c_str = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) };
        Ok(c_str.to_string_lossy().trim().to_string())
    }
}

impl Drop for ParakeetRecognizer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { aura_asr_destroy(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// Ultra-lightweight (<5 MB model, 1 CPU thread) continuous wake-word detector ("Hey Aura" / "Dis Aura").
#[allow(dead_code)]
pub struct WakeWordSpotter {
    ptr: *mut c_void,
}

unsafe impl Send for WakeWordSpotter {}

#[allow(dead_code)]
impl WakeWordSpotter {
    pub const DEFAULT_KEYWORDS_BPE: &'static str = "\
▁HE Y ▁A UR A @hey_aura\n\
▁HE Y ▁OR A @hey_aura\n\
▁HE Y ▁O RA @hey_aura\n\
▁HE ▁A UR A @hey_aura\n\
▁HE ▁OR A @hey_aura\n\
▁DIS ▁OR A @dis_aura\n\
▁DIS ▁A UR A @dis_aura\n";

    pub fn new(model_dir: &Path, score: f32, threshold: f32) -> Result<Self> {
        let encoder = model_dir.join("encoder-epoch-12-avg-2-chunk-16-left-64.int8.onnx");
        let decoder = model_dir.join("decoder-epoch-12-avg-2-chunk-16-left-64.int8.onnx");
        let joiner = model_dir.join("joiner-epoch-12-avg-2-chunk-16-left-64.int8.onnx");
        let tokens = model_dir.join("tokens.txt");

        for p in [&encoder, &decoder, &joiner, &tokens] {
            if !p.exists() {
                bail!("Fichier KWS manquant : {}", p.display());
            }
        }

        let c_enc = CString::new(encoder.to_string_lossy().as_bytes())?;
        let c_dec = CString::new(decoder.to_string_lossy().as_bytes())?;
        let c_join = CString::new(joiner.to_string_lossy().as_bytes())?;
        let c_tok = CString::new(tokens.to_string_lossy().as_bytes())?;
        let c_kw = CString::new(Self::DEFAULT_KEYWORDS_BPE)?;

        let ptr = unsafe {
            aura_kws_create(
                c_enc.as_ptr(),
                c_dec.as_ptr(),
                c_join.as_ptr(),
                c_tok.as_ptr(),
                c_kw.as_ptr(),
                score,
                threshold,
            )
        };
        if ptr.is_null() {
            bail!(
                "Impossible d'initialiser KeywordSpotter depuis {}",
                model_dir.display()
            );
        }
        Ok(Self { ptr })
    }

    /// Feeds 16 kHz mono float samples (`[-1.0, 1.0]`). Returns `Some(keyword)` on trigger.
    pub fn feed(&mut self, samples: &[f32]) -> Option<String> {
        if samples.is_empty() {
            return None;
        }
        let mut buf = [0_u8; 256];
        let hit = unsafe {
            aura_kws_feed(
                self.ptr,
                samples.as_ptr(),
                samples.len() as i32,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as i32,
            )
        };
        if hit != 0 {
            let c_str = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) };
            return Some(c_str.to_string_lossy().trim().to_string());
        }
        None
    }

    pub fn reset(&mut self) {
        unsafe { aura_kws_reset(self.ptr) };
    }
}

impl Drop for WakeWordSpotter {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { aura_kws_destroy(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}
