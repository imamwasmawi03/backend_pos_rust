use image::imageops::{self, FilterType};
use image::{DynamicImage, RgbImage};
use ort::{session::Session, value::Tensor};

use crate::dtos::dto_spoof::AntiSpoofMeta;

// ═════════════════════════════════════════════════════════════════════════════
// BAGIAN 1 — ANTI-SPOOF LAYER 1  (TIDAK DIUBAH)
// Texture check (5 cek voting, pada bbox wajah) + model ONNX AntiSpoofing_bin_*
// (hairymax/Face-AntiSpoofing) pada crop persegi wajah. Wajah dideteksi oleh
// pemanggil (SCRFD).
// ═════════════════════════════════════════════════════════════════════════════

/// Laplacian variance minimum — di bawah ini → blur → spoof
const THRESH_LAPLACIAN: f32 = 15.0;
/// Noise std minimum — di bawah ini → terlalu smooth → spoof
const THRESH_NOISE: f32 = 1.0;
/// Moiré score maksimum — di atas ini → pola layar → spoof
const THRESH_MOIRE: f32 = 2.5;
/// Saturasi minimum — di bawah ini → pudar → spoof
const THRESH_SATURATION: f32 = 20.0;
/// Highlight ratio maksimum — di atas ini → glare → spoof
const THRESH_HIGHLIGHT: f32 = 0.15;
/// Threshold rata-rata P(real) ensemble model agar dianggap REAL
const AS_MODEL_THRESHOLD: f32 = 0.6;
/// Minimal suara spoof dari cek tekstur agar dianggap spoof
const SPOOF_VOTE_MIN: u32 = 3;
/// true  → noise_std masuk voting (default)
/// false → exclude (kamera flagship dengan NR agresif sering FP)
const USE_NOISE_IN_VOTE: bool = true;

const DEFAULT_CROP_SCALE: f32 = 1.5;
/// Indeks kelas "real/live" pada output softmax (['Live', 'Spoof'] → 0).
const REAL_CLASS_IDX: usize = 0;

struct TextureResult {
    texture_spoof: bool,
    spoof_votes: u32,
    reason: String,
    lap_var: f32,
    noise_std: f32,
    moire_score: f32,
    mean_sat: f32,
    reflex_ratio: f32,
}

fn as_check_laplacian_blur(gray: &image::GrayImage) -> (bool, f32) {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let mut values: Vec<f32> = Vec::with_capacity((w - 2) * (h - 2));
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let get = |dx: usize, dy: usize| gray.get_pixel(dx as u32, dy as u32)[0] as f32;
            let lap =
                get(x, y) * 4.0 - get(x - 1, y) - get(x + 1, y) - get(x, y - 1) - get(x, y + 1);
            values.push(lap);
        }
    }
    let n = values.len() as f32;
    let mean = values.iter().sum::<f32>() / n;
    let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n;
    let var = (var * 100.0).round() / 100.0;
    (var < THRESH_LAPLACIAN, var)
}

fn as_check_noise_uniformity(gray: &image::GrayImage) -> (bool, f32) {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let pixels: Vec<f32> = gray.pixels().map(|p| p[0] as f32).collect();

    let r = 2usize;
    let mut blurred = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0f32;
            let mut cnt = 0u32;
            for dy in 0..=(r * 2) {
                let ny = y + dy;
                if ny < r || ny >= h + r {
                    continue;
                }
                let ny = ny - r;
                for dx in 0..=(r * 2) {
                    let nx = x + dx;
                    if nx < r || nx >= w + r {
                        continue;
                    }
                    let nx = nx - r;
                    sum += pixels[ny * w + nx];
                    cnt += 1;
                }
            }
            blurred[y * w + x] = sum / cnt as f32;
        }
    }
    let hf: Vec<f32> = pixels
        .iter()
        .zip(blurred.iter())
        .map(|(p, b)| p - b)
        .collect();
    let n = hf.len() as f32;
    let mean = hf.iter().sum::<f32>() / n;
    let std = (hf.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n).sqrt();
    let std = (std * 100.0).round() / 100.0;
    (std < THRESH_NOISE, std)
}

fn as_check_moire_pattern(gray: &image::GrayImage) -> (bool, f32) {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let r_inner = (w.min(h) / 8) as i32;
    let r_outer = (w.min(h) / 3) as i32;
    let cy = (h / 2) as i32;
    let cx = (w / 2) as i32;

    let mut mid_sum = 0.0f32;
    let mut mid_cnt = 0u32;
    let mut tot_sum = 0.0f32;
    let mut tot_cnt = 0u32;

    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let get = |dx: usize, dy: usize| gray.get_pixel(dx as u32, dy as u32)[0] as f32;
            let lap = (get(x, y) * 8.0
                - get(x - 1, y - 1)
                - get(x, y - 1)
                - get(x + 1, y - 1)
                - get(x - 1, y)
                - get(x + 1, y)
                - get(x - 1, y + 1)
                - get(x, y + 1)
                - get(x + 1, y + 1))
            .abs();
            tot_sum += lap;
            tot_cnt += 1;
            let dist = (((x as i32 - cx).pow(2) + (y as i32 - cy).pow(2)) as f32).sqrt() as i32;
            if dist > r_inner && dist < r_outer {
                mid_sum += lap;
                mid_cnt += 1;
            }
        }
    }
    if tot_cnt == 0 || mid_cnt == 0 {
        return (false, 0.0);
    }
    let score = (mid_sum / mid_cnt as f32) / (tot_sum / tot_cnt as f32 + 1e-8);
    let score = (score * 10000.0).round() / 10000.0;
    (score > THRESH_MOIRE, score)
}

fn as_check_color_saturation(rgb: &image::RgbImage) -> (bool, f32) {
    let total = rgb.width() * rgb.height();
    if total == 0 {
        return (true, 0.0);
    }
    let sat_sum: f32 = rgb
        .pixels()
        .map(|p| {
            let r = p[0] as f32 / 255.0;
            let g = p[1] as f32 / 255.0;
            let b = p[2] as f32 / 255.0;
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            if max < 1e-6 {
                0.0
            } else {
                ((max - min) / max) * 255.0
            }
        })
        .sum();
    let mean = (sat_sum / total as f32 * 100.0).round() / 100.0;
    (mean < THRESH_SATURATION, mean)
}

fn as_check_reflection(rgb: &image::RgbImage) -> (bool, f32) {
    let total = rgb.width() * rgb.height();
    if total == 0 {
        return (false, 0.0);
    }
    let bright = rgb
        .pixels()
        .filter(|p| (p[0] as u32 + p[1] as u32 + p[2] as u32) / 3 > 240)
        .count() as f32;
    let ratio = (bright / total as f32 * 10000.0).round() / 10000.0;
    (ratio > THRESH_HIGHLIGHT, ratio)
}

fn as_analyze_texture(img: &DynamicImage, bbox: [i32; 4]) -> TextureResult {
    let [bx, by, bw, bh] = bbox;
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let x1 = bx.max(0) as u32;
    let y1 = by.max(0) as u32;
    let x2 = (bx + bw).min(iw) as u32;
    let y2 = (by + bh).min(ih) as u32;

    if x2 < x1 + 8 || y2 < y1 + 8 {
        return TextureResult {
            texture_spoof: false,
            spoof_votes: 0,
            reason: "crop terlalu kecil".into(),
            lap_var: 0.0,
            noise_std: 0.0,
            moire_score: 0.0,
            mean_sat: 0.0,
            reflex_ratio: 0.0,
        };
    }

    let face = img.crop_imm(x1, y1, x2 - x1, y2 - y1);
    let gray = face.to_luma8();
    let rgb = face.to_rgb8();

    let (blur_spoof, lap_var) = as_check_laplacian_blur(&gray);
    let (noise_spoof, noise_std) = as_check_noise_uniformity(&gray);
    let (moire_spoof, moire_score) = as_check_moire_pattern(&gray);
    let (color_spoof, mean_sat) = as_check_color_saturation(&rgb);
    let (reflex_spoof, reflex_ratio) = as_check_reflection(&rgb);

    let mut votes = vec![blur_spoof, moire_spoof, color_spoof, reflex_spoof];
    if USE_NOISE_IN_VOTE {
        votes.insert(1, noise_spoof);
    }

    let spoof_votes = votes.iter().filter(|&&v| v).count() as u32;
    let texture_spoof = spoof_votes >= SPOOF_VOTE_MIN;

    let mut reasons: Vec<String> = Vec::new();
    if blur_spoof {
        reasons.push(format!("blur(lap={lap_var})"));
    }
    if noise_spoof {
        reasons.push(format!("smooth(noise={noise_std})"));
    }
    if moire_spoof {
        reasons.push(format!("moire(score={moire_score})"));
    }
    if color_spoof {
        reasons.push(format!("pudar(sat={mean_sat})"));
    }
    if reflex_spoof {
        reasons.push(format!("glare(ratio={reflex_ratio})"));
    }

    TextureResult {
        texture_spoof,
        spoof_votes,
        reason: if reasons.is_empty() {
            "OK".into()
        } else {
            reasons.join(", ")
        },
        lap_var,
        noise_std,
        moire_score,
        mean_sat,
        reflex_ratio,
    }
}

fn as_crop_face(img: &RgbImage, bbox: [f32; 4], scale: f32, size: u32) -> RgbImage {
    let (iw, ih) = img.dimensions();
    let side = (bbox[2] - bbox[0]).max(bbox[3] - bbox[1]) * scale;
    let xc = (bbox[0] + bbox[2]) / 2.0;
    let yc = (bbox[1] + bbox[3]) / 2.0;

    let sx0 = xc - side / 2.0;
    let sy0 = yc - side / 2.0;

    let ix0 = sx0.max(0.0);
    let iy0 = sy0.max(0.0);
    let ix1 = (sx0 + side).min(iw as f32);
    let iy1 = (sy0 + side).min(ih as f32);

    let mut canvas = RgbImage::new(size, size);
    if side < 1.0 || ix1 - ix0 < 1.0 || iy1 - iy0 < 1.0 {
        return canvas;
    }

    let k = size as f32 / side;
    let dx = ((ix0 - sx0) * k).round() as i64;
    let dy = ((iy0 - sy0) * k).round() as i64;
    let dw = (((ix1 - ix0) * k).round() as u32).clamp(1, size);
    let dh = (((iy1 - iy0) * k).round() as u32).clamp(1, size);

    let cx = ix0.floor() as u32;
    let cy = iy0.floor() as u32;
    let cw = ((ix1 - ix0).round() as u32).clamp(1, iw - cx);
    let ch = ((iy1 - iy0).round() as u32).clamp(1, ih - cy);

    let region = imageops::crop_imm(img, cx, cy, cw, ch).to_image();
    let resized = imageops::resize(&region, dw, dh, FilterType::Triangle);
    imageops::replace(&mut canvas, &resized, dx, dy);
    canvas
}

fn as_run_model(session: &mut Session, face: &RgbImage) -> anyhow::Result<[f32; 2]> {
    let (w, h) = face.dimensions();
    let (w, h) = (w as usize, h as usize);

    let mut data = vec![0f32; 3 * h * w];
    for (x, y, p) in face.enumerate_pixels() {
        let i = y as usize * w + x as usize;
        data[i] = p[2] as f32 / 255.0; // B
        data[h * w + i] = p[1] as f32 / 255.0; // G
        data[2 * h * w + i] = p[0] as f32 / 255.0; // R
    }
    let input = Tensor::from_array(([1usize, 3, h, w], data))?;

    let raw: Vec<f32> = {
        let outputs = session.run(ort::inputs![input])?;
        let (_, scores) = outputs[0].try_extract_tensor::<f32>()?;
        scores.to_vec()
    };

    if raw.len() != 2 {
        anyhow::bail!("Output model harus 2 kelas (biner), dapat {}", raw.len());
    }

    let max = raw.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let exp: Vec<f32> = raw.iter().map(|x| (x - max).exp()).collect();
    let sum: f32 = exp.iter().sum();
    let softmax: Vec<f32> = exp.iter().map(|x| x / sum).collect();

    let p_real = softmax[REAL_CLASS_IDX];
    let p_spoof = softmax[1 - REAL_CLASS_IDX];

    tracing::debug!(
        "AntiSpoof raw: [{:.4}, {:.4}] → p_real={:.4}, p_spoof={:.4}",
        raw[0],
        raw[1],
        p_real,
        p_spoof
    );

    Ok([p_real, p_spoof])
}

pub struct AntiSpoofOutput {
    pub is_real: bool,
    pub label: &'static str,
    pub confidence: f32,
    pub spoof_type: Option<&'static str>,
    pub texture_reason: String,
    pub lap_var: f32,
    pub noise_std: f32,
    pub moire_score: f32,
    pub mean_sat: f32,
    pub reflex_ratio: f32,
    pub spoof_votes: u32,
}

pub fn predict_anti_spoof(
    img: &DynamicImage,
    face_bbox: [f32; 4], // x1, y1, x2, y2 (piksel gambar asli)
    anti_spoof_sessions: &mut Vec<(Session, AntiSpoofMeta)>,
) -> Result<AntiSpoofOutput, String> {
    if anti_spoof_sessions.is_empty() {
        return Err("Tidak ada model anti-spoof yang dimuat".to_string());
    }

    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let x1 = face_bbox[0].clamp(0.0, iw);
    let y1 = face_bbox[1].clamp(0.0, ih);
    let x2 = face_bbox[2].clamp(0.0, iw);
    let y2 = face_bbox[3].clamp(0.0, ih);
    if x2 - x1 < 1.0 || y2 - y1 < 1.0 {
        return Err("Bounding box wajah tidak valid".to_string());
    }

    let tex = as_analyze_texture(
        img,
        [x1 as i32, y1 as i32, (x2 - x1) as i32, (y2 - y1) as i32],
    );

    if tex.texture_spoof {
        return Ok(AntiSpoofOutput {
            is_real: false,
            label: "SPOOF",
            confidence: 0.0,
            spoof_type: Some("texture"),
            texture_reason: tex.reason,
            lap_var: tex.lap_var,
            noise_std: tex.noise_std,
            moire_score: tex.moire_score,
            mean_sat: tex.mean_sat,
            reflex_ratio: tex.reflex_ratio,
            spoof_votes: tex.spoof_votes,
        });
    }

    let rgb = img.to_rgb8();
    let (mut real_sum, mut spoof_sum, mut ok_cnt) = (0.0f32, 0.0f32, 0u32);

    for (session, meta) in anti_spoof_sessions.iter_mut() {
        let scale = meta.scale.unwrap_or(DEFAULT_CROP_SCALE);
        let crop = as_crop_face(&rgb, face_bbox, scale, meta.w_input);
        match as_run_model(session, &crop) {
            Ok([p_real, p_spoof]) => {
                real_sum += p_real;
                spoof_sum += p_spoof;
                ok_cnt += 1;
            }
            Err(e) => tracing::warn!("AntiSpoof model {:?} error: {e}", meta.path),
        }
    }

    if ok_cnt == 0 {
        return Err("Semua model anti-spoof gagal dijalankan".to_string());
    }

    let n = ok_cnt as f32;
    let p_real = ((real_sum / n) * 10000.0).round() / 10000.0;
    let p_spoof = ((spoof_sum / n) * 10000.0).round() / 10000.0;
    let is_real = p_real >= AS_MODEL_THRESHOLD;

    tracing::info!(
        "AntiSpoof ensemble ({} model): p_real={:.4} p_spoof={:.4} → {}",
        ok_cnt,
        p_real,
        p_spoof,
        if is_real { "REAL" } else { "SPOOF" },
    );

    Ok(AntiSpoofOutput {
        is_real,
        label: if is_real { "REAL" } else { "SPOOF" },
        confidence: p_real,
        spoof_type: None,
        texture_reason: tex.reason,
        lap_var: tex.lap_var,
        noise_std: tex.noise_std,
        moire_score: tex.moire_score,
        mean_sat: tex.mean_sat,
        reflex_ratio: tex.reflex_ratio,
        spoof_votes: tex.spoof_votes,
    })
}

// ═════════════════════════════════════════════════════════════════════════════
// BAGIAN 2 — COMBINED LIVENESS (DITULIS ULANG)
//
// Perubahan utama:
//  1. Menerima bbox wajah (SCRFD) → kontras wajah-latar dihitung dari wajah
//     sungguhan, memakai median, dan tanpa area bawah (leher/baju).
//  2. Gambar di-downscale (MAX_SIDE) agar tidak berat; bbox ikut diskalakan.
//  3. Reject bertingkat:
//       - STRONG  : sinyal hampir pasti spoof → selalu hard reject.
//       - STYLE   : fitur "gaya" (studio/latar/kulit mulus) → hard reject hanya
//                   jika model sendiri ragu (model_score < MODEL_CONFIDENT)
//                   dan nilainya SANGAT ekstrem.
//       - sisanya jadi skor lunak berbobot; model mendapat bobot 0.45.
//  4. studio_fingerprint tidak lagi dead code (threshold smooth < aturan tunggal).
//  5. [FIX] check_liveness kini memakai praproses Silent-Face yang benar:
//       crop wajah (skala 2.7), BGR, nilai 0–255 (tanpa /255), kelas real = 1.
//       Sebelumnya: seluruh gambar, RGB, /255, kelas 2 → output hampir konstan.
//
// PENTING: semua angka threshold & normalisasi di bawah adalah titik awal.
// Kalibrasi dengan data real/spoof Anda (lihat log "Liveness analysis detail").
// Downscale mengubah nilai noise/laplacian/moire dibanding versi lama.
// Setelah fix #5, distribusi model_score berubah → kalibrasi ulang MODEL_CONFIDENT
// dan FINAL_THRESHOLD.
// ═════════════════════════════════════════════════════════════════════════════

/// Sisi terpanjang maksimum untuk analisis heuristik.
const MAX_SIDE: u32 = 960;
/// Jika model ≥ ini, aturan STYLE tidak boleh hard reject.
const MODEL_CONFIDENT: f32 = 0.85;
/// Threshold skor akhir.
const FINAL_THRESHOLD: f32 = 0.60;
/// Indeks kelas "real" pada output silent_face.onnx (softmax).
/// Output = [spoof, REAL, spoof] → real = indeks 1.
const LIVENESS_REAL_IDX: usize = 1;
/// Skala crop wajah untuk MiniFASNetV2 (2.7_80x80). Jika model Anda V1SE → 4.0.
const LIVENESS_CROP_SCALE: f32 = 2.7;
/// Ukuran input model silent_face.
const LIVENESS_INPUT: u32 = 80;
/// true  → latar yang nyaris tanpa noise (backdrop studio / render AI) = hard reject,
///         walau model yakin. Akan ikut menolak foto mode potret/bokeh dan HP dengan
///         noise reduction sangat agresif → uji dulu pada data asli Anda.
/// false → hanya jadi penalti lunak pada skor akhir.
const STRICT_SYNTHETIC_BG: bool = false;
/// Std noise latar di bawah ini dianggap "tidak wajar mulus" (foto contoh: ~0.25).
const BG_NOISE_MIN: f32 = 0.35;

/// true → tolak foto yang memperlihatkan bingkai layar (bezel gelap di ≥3 sisi
///        mengelilingi area terang berisi wajah). Dibuat & diuji untuk 1 sampel
///        (foto layar laptop). Lihat catatan risiko di screen_bezel_detect().
const DETECT_SCREEN_BEZEL: bool = true;
/// Minimal lebar margin gelap (fraksi sisi gambar) agar dihitung sebagai bezel.
const BEZEL_MIN_MARGIN: f32 = 0.04;
/// Margin dianggap gelap jika rata-rata luminansnya < rasio × luminans area tengah.
const BEZEL_DARK_RATIO: f32 = 0.5;
/// Minimal jumlah sisi (dari 4) yang berbezel gelap.
const BEZEL_MIN_SIDES: u32 = 3;

/// true → tolak foto yang memperlihatkan pola periodik layar (moiré / grid piksel)
///        pada patch wajah resolusi asli. Disetel dari 11 foto layar + 2 foto asli:
///        spoof 108–330 (yang tanpa bezel), real 9–21 → ambang 50.
const DETECT_SCREEN_MOIRE: bool = true;
/// Sisi patch (pangkat 2) yang diambil di sekitar pusat wajah, TANPA resize.
const SCREEN_FFT_PATCH: usize = 512;
/// Rasio puncak/median spektrum pada band frekuensi 0.25–0.95 yang dianggap layar.
const SCREEN_FFT_PEAK_MAX: f32 = 50.0;

/// true  → perilaku & ambang VERSI LAMA: semua aturan hard reject aktif, tanpa
///         pengecualian saat model yakin (foto studio berlatar biru → ditolak lewat sky_bg).
/// false → ambang longgar + aturan "style" hanya aktif jika model ragu.
const LEGACY_STRICT: bool = false;

struct Limits {
    texture_var_min: f32,
    glare_max: f32,
    moire_max: f32,
    corr_max: f32,
    sat_uni_min: f32,
    bg_uni_min: f32,
    sym_min: f32,
    noise_min: f32,
    dark_max: f32,
    sky_max: f32,
    contrast_max: f32,
    smooth_max: f32,
    fp_contrast: f32,
    fp_smooth: f32,
}

/// Ambang versi lama (nilai persis dari kode awal).
const LEGACY: Limits = Limits {
    texture_var_min: 400.0,
    glare_max: 0.10,
    moire_max: 0.30,
    corr_max: 0.92,
    sat_uni_min: 0.01,
    bg_uni_min: 150.0,
    sym_min: 8.0,
    noise_min: 0.8,
    dark_max: 0.60,
    sky_max: 0.50,
    contrast_max: 35.0,
    smooth_max: 0.92,
    fp_contrast: 30.0,
    fp_smooth: 0.92,
};

/// Ambang longgar (versi saya sebelumnya).
const RELAXED: Limits = Limits {
    texture_var_min: 150.0,
    glare_max: 0.25,
    moire_max: 0.30,
    corr_max: 0.97,
    sat_uni_min: 0.005,
    bg_uni_min: 50.0,
    sym_min: 3.0,
    noise_min: 0.5,
    dark_max: 0.85,
    sky_max: 0.70,
    contrast_max: 60.0,
    smooth_max: 0.95,
    fp_contrast: 40.0,
    fp_smooth: 0.90,
};

fn texture_variance_check(gray: &image::GrayImage) -> f32 {
    let pixels: Vec<f32> = gray.pixels().map(|p| p[0] as f32).collect();
    let mean = pixels.iter().sum::<f32>() / pixels.len() as f32;
    pixels.iter().map(|p| (p - mean).powi(2)).sum::<f32>() / pixels.len() as f32
}

fn screen_glare_score(rgb: &RgbImage) -> f32 {
    let total = rgb.width() * rgb.height();
    let mut highlight_count = 0u32;
    for pixel in rgb.pixels() {
        let r = pixel[0] as f32;
        let g = pixel[1] as f32;
        let b = pixel[2] as f32;
        let brightness = (r + g + b) / 3.0;
        let balance = (r - g).abs() + (g - b).abs() + (r - b).abs();
        if brightness > 220.0 && balance < 30.0 {
            highlight_count += 1;
        }
    }
    highlight_count as f32 / total as f32
}

fn moire_score(gray: &image::GrayImage) -> f32 {
    let width = gray.width() as usize;
    let height = gray.height() as usize;
    let mut edge_count = 0u32;
    let total = ((width - 2) * (height - 2)) as f32;
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let get = |dx: usize, dy: usize| gray.get_pixel(dx as u32, dy as u32)[0] as i32;
            let lap = (get(x, y) * 8)
                - get(x - 1, y - 1)
                - get(x, y - 1)
                - get(x + 1, y - 1)
                - get(x - 1, y)
                - get(x + 1, y)
                - get(x - 1, y + 1)
                - get(x, y + 1)
                - get(x + 1, y + 1);
            if lap.abs() > 30 {
                edge_count += 1;
            }
        }
    }
    edge_count as f32 / total
}

fn laplacian_variance(gray: &image::GrayImage) -> f32 {
    let width = gray.width() as usize;
    let height = gray.height() as usize;
    let x_start = width / 4;
    let x_end = width * 3 / 4;
    let y_start = height / 4;
    let y_end = height * 3 / 4;
    let mut values: Vec<f32> = Vec::new();
    for y in y_start.max(1)..y_end.min(height - 1) {
        for x in x_start.max(1)..x_end.min(width - 1) {
            let get = |dx: usize, dy: usize| gray.get_pixel(dx as u32, dy as u32)[0] as f32;
            let lap = get(x, y) * 8.0
                - get(x - 1, y - 1)
                - get(x, y - 1)
                - get(x + 1, y - 1)
                - get(x - 1, y)
                - get(x + 1, y)
                - get(x - 1, y + 1)
                - get(x, y + 1)
                - get(x + 1, y + 1);
            values.push(lap);
        }
    }
    if values.is_empty() {
        return 0.0;
    }
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32
}

fn channel_correlation_score(rgb: &RgbImage) -> f32 {
    let pixels: Vec<(f32, f32, f32)> = rgb
        .pixels()
        .map(|p| (p[0] as f32, p[1] as f32, p[2] as f32))
        .collect();
    let n = pixels.len() as f32;
    let mean_r = pixels.iter().map(|p| p.0).sum::<f32>() / n;
    let mean_g = pixels.iter().map(|p| p.1).sum::<f32>() / n;
    let mean_b = pixels.iter().map(|p| p.2).sum::<f32>() / n;
    let (mut cov_rg, mut cov_rb, mut var_r, mut var_g, mut var_b) = (0.0f32, 0.0, 0.0, 0.0, 0.0);
    for (r, g, b) in &pixels {
        let (dr, dg, db) = (r - mean_r, g - mean_g, b - mean_b);
        cov_rg += dr * dg;
        cov_rb += dr * db;
        var_r += dr * dr;
        var_g += dg * dg;
        var_b += db * db;
    }
    let corr_rg = cov_rg / (var_r.sqrt() * var_g.sqrt() + 1e-6);
    let corr_rb = cov_rb / (var_r.sqrt() * var_b.sqrt() + 1e-6);
    (corr_rg.abs() + corr_rb.abs()) / 2.0
}

fn chromatic_aberration_score(rgb: &RgbImage) -> f32 {
    let width = rgb.width() as usize;
    let height = rgb.height() as usize;
    let border_x = (width as f32 * 0.15) as usize;
    let border_y = (height as f32 * 0.15) as usize;
    let mut diff_sum = 0.0f32;
    let mut count = 0u32;
    for y in 0..height {
        for x in 0..width {
            if x < border_x || x >= width - border_x || y < border_y || y >= height - border_y {
                let p = rgb.get_pixel(x as u32, y as u32);
                diff_sum += (p[0] as f32 - p[2] as f32).abs();
                count += 1;
            }
        }
    }
    if count == 0 {
        return 0.0;
    }
    diff_sum / count as f32
}

fn saturation_uniformity_score(rgb: &RgbImage) -> f32 {
    let sats: Vec<f32> = rgb
        .pixels()
        .map(|p| {
            let r = p[0] as f32 / 255.0;
            let g = p[1] as f32 / 255.0;
            let b = p[2] as f32 / 255.0;
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            if max < 1e-6 {
                0.0
            } else {
                (max - min) / max
            }
        })
        .collect();
    let mean = sats.iter().sum::<f32>() / sats.len() as f32;
    sats.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / sats.len() as f32
}

fn background_uniformity_score(rgb: &RgbImage) -> f32 {
    let w = rgb.width() as usize;
    let h = rgb.height() as usize;
    let bx = (w as f32 * 0.10) as usize;
    let by = (h as f32 * 0.10) as usize;
    let mut bp: Vec<(f32, f32, f32)> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if x < bx || x >= w - bx || y < by || y >= h - by {
                let p = rgb.get_pixel(x as u32, y as u32);
                bp.push((p[0] as f32, p[1] as f32, p[2] as f32));
            }
        }
    }
    if bp.is_empty() {
        return 0.0;
    }
    let n = bp.len() as f32;
    let mr = bp.iter().map(|p| p.0).sum::<f32>() / n;
    let mg = bp.iter().map(|p| p.1).sum::<f32>() / n;
    let mb = bp.iter().map(|p| p.2).sum::<f32>() / n;
    bp.iter()
        .map(|p| (p.0 - mr).powi(2) + (p.1 - mg).powi(2) + (p.2 - mb).powi(2))
        .sum::<f32>()
        / n
}

fn lighting_symmetry_score(gray: &image::GrayImage) -> f32 {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let mut diff_sum = 0.0f32;
    let mut count = 0u32;
    for y in 0..h {
        for x in 0..w / 2 {
            let l = gray.get_pixel(x as u32, y as u32)[0] as f32;
            let r = gray.get_pixel((w - 1 - x) as u32, y as u32)[0] as f32;
            diff_sum += (l - r).abs();
            count += 1;
        }
    }
    if count == 0 {
        return 255.0;
    }
    diff_sum / count as f32
}

fn noise_level_score(gray: &image::GrayImage) -> f32 {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let mut noise_sum = 0.0f32;
    let mut count = 0u32;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let center = gray.get_pixel(x as u32, y as u32)[0] as f32;
            let nb = [
                gray.get_pixel((x - 1) as u32, (y - 1) as u32)[0] as f32,
                gray.get_pixel(x as u32, (y - 1) as u32)[0] as f32,
                gray.get_pixel((x + 1) as u32, (y - 1) as u32)[0] as f32,
                gray.get_pixel((x - 1) as u32, y as u32)[0] as f32,
                gray.get_pixel((x + 1) as u32, y as u32)[0] as f32,
                gray.get_pixel((x - 1) as u32, (y + 1) as u32)[0] as f32,
                gray.get_pixel(x as u32, (y + 1) as u32)[0] as f32,
                gray.get_pixel((x + 1) as u32, (y + 1) as u32)[0] as f32,
            ];
            let lm = nb.iter().sum::<f32>() / 8.0;
            let diff = (center - lm).abs();
            if diff > 0.5 && diff < 40.0 {
                noise_sum += diff;
                count += 1;
            }
        }
    }
    if count < 100 {
        return 5.0;
    }
    noise_sum / count as f32
}

// ── Kontras wajah vs latar, berbasis bbox SCRFD ───────────────────────────────
// - inti wajah  : 50% tengah bbox (hindari rambut / tepi / dagu)
// - latar       : sisi kiri & kanan di luar bbox×1.4, hanya di atas level dagu
//                 (tidak mengikutkan leher / baju / bahu)
// - median      : tahan terhadap objek, rambut, hijab yang nyasar
fn median_u8(v: &mut [u8]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some(v[v.len() / 2] as f32)
}

fn face_bg_contrast_bbox(gray: &image::GrayImage, bbox: [f32; 4]) -> Option<f32> {
    let (iw, ih) = (gray.width() as f32, gray.height() as f32);
    let (bw, bh) = (bbox[2] - bbox[0], bbox[3] - bbox[1]);
    if bw < 8.0 || bh < 8.0 {
        return None;
    }
    let (cx, cy) = ((bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0);

    let x0 = (cx - bw * 1.5).max(0.0) as u32;
    let x1 = (cx + bw * 1.5).min(iw - 1.0) as u32;
    let y0 = (cy - bh).max(0.0) as u32;
    let y1 = (cy + bh).min(ih - 1.0) as u32;

    let (mut face, mut bg) = (Vec::new(), Vec::new());
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (fx, fy) = (x as f32, y as f32);
            let v = gray.get_pixel(x, y)[0];
            if (fx - cx).abs() < bw * 0.25 && (fy - cy).abs() < bh * 0.25 {
                face.push(v);
            } else if (fx - cx).abs() > bw * 0.7 && fy < cy + bh * 0.5 {
                bg.push(v);
            }
        }
    }
    Some((median_u8(&mut face)? - median_u8(&mut bg)?).abs())
}

// ── Noise frekuensi tinggi pada LATAR (area kiri/kanan wajah, di atas dagu) ──────
// Latar asli (dinding, ruangan, luar ruang) hampir selalu punya noise sensor/tekstur
// (std ≈ 1–3). Backdrop studio yang di-retouch atau latar hasil render/AI sangat
// mulus (std < 0.4). Ukuran: std selisih piksel terhadap rata-rata 3×3.
fn background_noise_bbox(gray: &image::GrayImage, bbox: [f32; 4]) -> Option<f32> {
    let (iw, ih) = (gray.width() as usize, gray.height() as usize);
    let (bw, bh) = (bbox[2] - bbox[0], bbox[3] - bbox[1]);
    if bw < 8.0 || bh < 8.0 || iw < 4 || ih < 4 {
        return None;
    }
    let (cx, cy) = ((bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0);
    let y_end = ((cy + bh * 0.5).max(2.0) as usize).min(ih - 1);

    let (mut sum, mut sum2, mut n) = (0.0f64, 0.0f64, 0u32);
    for y in (1..y_end).step_by(2) {
        for x in (1..iw - 1).step_by(2) {
            if (x as f32 - cx).abs() <= bw * 0.7 {
                continue;
            }
            let mut m = 0.0f32;
            for dy in 0..3usize {
                for dx in 0..3usize {
                    m += gray.get_pixel((x + dx - 1) as u32, (y + dy - 1) as u32)[0] as f32;
                }
            }
            let d = (gray.get_pixel(x as u32, y as u32)[0] as f32 - m / 9.0) as f64;
            sum += d;
            sum2 += d * d;
            n += 1;
        }
    }
    if n < 500 {
        return None;
    }
    let mean = sum / n as f64;
    Some(((sum2 / n as f64 - mean * mean).max(0.0).sqrt()) as f32)
}

// ── Deteksi bingkai layar (foto dari layar laptop/monitor/HP) ─────────────────
// Foto layar biasanya memperlihatkan area terang (isi layar) yang dikelilingi
// tepi gelap (bezel / meja) di sedikitnya 3 sisi, dan wajah berada di dalam area
// terang itu. Selfie asli full-frame tidak punya margin gelap seperti itu.
//
// Langkah:
//   1. profil rata-rata luminans per kolom & per baris (di-smooth)
//   2. area "terang" = rentang yang luminansnya > 0.5 × rata-rata area tengah
//   3. tiap sisi dihitung berbezel jika marginnya ≥ 4% dan rata-ratanya gelap
//   4. layar jika ≥ 3 sisi berbezel, rentang terang ≥ 50% gambar, dan pusat wajah
//      berada di dalam rentang itu
//
// RISIKO false positive: selfie di ruangan sangat gelap, latar hitam/letterbox,
// atau vignette kuat bisa terdeteksi. Ambang ini disetel dari 1 sampel saja.
fn screen_bezel_detect(gray: &image::GrayImage, bbox: [f32; 4]) -> (bool, u32) {
    let (w, h) = (gray.width() as usize, gray.height() as usize);
    if w < 64 || h < 64 {
        return (false, 0);
    }
    let mut cm = vec![0f32; w];
    let mut rm = vec![0f32; h];
    for y in 0..h {
        for x in 0..w {
            let v = gray.get_pixel(x as u32, y as u32)[0] as f32;
            cm[x] += v;
            rm[y] += v;
        }
    }
    for v in cm.iter_mut() {
        *v /= h as f32;
    }
    for v in rm.iter_mut() {
        *v /= w as f32;
    }

    fn smooth(v: &[f32], k: usize) -> Vec<f32> {
        let r = k / 2;
        (0..v.len())
            .map(|i| {
                let a = i.saturating_sub(r);
                let b = (i + r + 1).min(v.len());
                v[a..b].iter().sum::<f32>() / (b - a) as f32
            })
            .collect()
    }
    let cs = smooth(&cm, (w / 100).max(3) | 1);
    let rs = smooth(&rm, (h / 100).max(3) | 1);

    // luminans area tengah (50% × 50%)
    let (mut sum, mut n) = (0.0f64, 0u64);
    for y in h / 4..3 * h / 4 {
        for x in w / 4..3 * w / 4 {
            sum += gray.get_pixel(x as u32, y as u32)[0] as f64;
            n += 1;
        }
    }
    let inner = (sum / n.max(1) as f64) as f32;
    if inner < 20.0 {
        return (false, 0);
    }
    let thr = BEZEL_DARK_RATIO * inner;

    let first = |v: &[f32]| v.iter().position(|&a| a > thr);
    let last = |v: &[f32]| v.iter().rposition(|&a| a > thr);
    let (Some(x0), Some(x1), Some(y0), Some(y1)) = (first(&cs), last(&cs), first(&rs), last(&rs))
    else {
        return (false, 0);
    };

    let mean = |v: &[f32]| {
        if v.is_empty() {
            f32::MAX
        } else {
            v.iter().sum::<f32>() / v.len() as f32
        }
    };
    let dark = |margin: f32, strip_mean: f32| {
        margin >= BEZEL_MIN_MARGIN && strip_mean < BEZEL_DARK_RATIO * inner
    };

    let mut sides = 0u32;
    if dark(x0 as f32 / w as f32, mean(&cm[..x0])) {
        sides += 1;
    }
    if dark((w - 1 - x1) as f32 / w as f32, mean(&cm[x1 + 1..])) {
        sides += 1;
    }
    if dark(y0 as f32 / h as f32, mean(&rm[..y0])) {
        sides += 1;
    }
    if dark((h - 1 - y1) as f32 / h as f32, mean(&rm[y1 + 1..])) {
        sides += 1;
    }

    let span_ok = (x1 - x0 + 1) as f32 / w as f32 >= 0.5 && (y1 - y0 + 1) as f32 / h as f32 >= 0.5;
    let (fx, fy) = ((bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0);
    let face_ok = fx >= x0 as f32 && fx <= x1 as f32 && fy >= y0 as f32 && fy <= y1 as f32;

    (sides >= BEZEL_MIN_SIDES && span_ok && face_ok, sides)
}

// ── FFT 1D radix-2 (in-place), panjang harus pangkat 2 ─────────────────────────
fn fft_1d(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let half = len / 2;
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        let tw: Vec<(f32, f32)> = (0..half)
            .map(|k| ((ang * k as f64).cos() as f32, (ang * k as f64).sin() as f32))
            .collect();
        let mut i = 0usize;
        while i < n {
            for k in 0..half {
                let (cr, ci) = tw[k];
                let (ur, ui) = (re[i + k], im[i + k]);
                let (xr, xi) = (re[i + k + half], im[i + k + half]);
                let vr = xr * cr - xi * ci;
                let vi = xr * ci + xi * cr;
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + half] = ur - vr;
                im[i + k + half] = ui - vi;
            }
            i += len;
        }
        len <<= 1;
    }
}

// ── Pola periodik layar (moiré / grid piksel) pada patch wajah ─────────────────
// Dihitung pada gambar ASLI (sebelum downscale) karena pola ini hilang jika
// gambar diperkecil. Patch SCREEN_FFT_PATCH×SCREEN_FFT_PATCH diambil di sekitar
// pusat wajah tanpa resize, diberi jendela Hann, lalu FFT 2D. Hasil = puncak
// magnitudo / median magnitudo pada band radial 0.25–0.95 dari frekuensi Nyquist.
// Foto asli → spektrum halus (rasio rendah). Foto layar → puncak periodik (tinggi).
//
// RISIKO: JPEG terkompresi berat memunculkan puncak blok 8×8; gambar < 512 px
// tidak diperiksa (None). Ambang disetel dari 13 foto saja.
fn screen_fft_peak(img: &DynamicImage, bbox: [f32; 4]) -> Option<f32> {
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let p = SCREEN_FFT_PATCH;
    if !p.is_power_of_two() || iw < p || ih < p {
        return None;
    }
    let (cx, cy) = ((bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0);
    let x0 = ((cx - p as f32 / 2.0).round().max(0.0) as usize).min(iw - p);
    let y0 = ((cy - p as f32 / 2.0).round().max(0.0) as usize).min(ih - p);
    let gray = img
        .crop_imm(x0 as u32, y0 as u32, p as u32, p as u32)
        .to_luma8();

    let mean = gray.pixels().map(|v| v[0] as f32).sum::<f32>() / (p * p) as f32;
    let hann: Vec<f32> = (0..p)
        .map(|n| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * n as f32 / (p - 1) as f32).cos())
        .collect();

    let mut re = vec![0f32; p * p];
    let mut im = vec![0f32; p * p];
    for y in 0..p {
        for x in 0..p {
            re[y * p + x] =
                (gray.get_pixel(x as u32, y as u32)[0] as f32 - mean) * hann[y] * hann[x];
        }
    }
    // baris
    for r in 0..p {
        fft_1d(&mut re[r * p..(r + 1) * p], &mut im[r * p..(r + 1) * p]);
    }
    // kolom
    let mut cr = vec![0f32; p];
    let mut ci = vec![0f32; p];
    for c in 0..p {
        for r in 0..p {
            cr[r] = re[r * p + c];
            ci[r] = im[r * p + c];
        }
        fft_1d(&mut cr, &mut ci);
        for r in 0..p {
            re[r * p + c] = cr[r];
            im[r * p + c] = ci[r];
        }
    }

    let half = (p / 2) as i32;
    let (lo, hi) = (0.25 * half as f32, 0.95 * half as f32);
    let mut mags: Vec<f32> = Vec::new();
    for v in 0..p {
        let fv = if (v as i32) < half {
            v as i32
        } else {
            v as i32 - p as i32
        };
        for u in 0..p {
            let fu = if (u as i32) < half {
                u as i32
            } else {
                u as i32 - p as i32
            };
            let r = ((fu * fu + fv * fv) as f32).sqrt();
            if r > lo && r < hi {
                let m = (re[v * p + u].powi(2) + im[v * p + u].powi(2)).sqrt();
                mags.push(m);
            }
        }
    }
    if mags.is_empty() {
        return None;
    }
    let peak = mags.iter().cloned().fold(0.0f32, f32::max);
    let mid = mags.len() / 2;
    mags.select_nth_unstable_by(mid, |a, b| {
        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
    });
    let median = mags[mid];
    if median <= 0.0 {
        return None;
    }
    Some(peak / median)
}

fn dark_background_score(rgb: &RgbImage) -> f32 {
    let w = rgb.width() as usize;
    let h = rgb.height() as usize;
    let bx = (w as f32 * 0.10) as usize;
    let by = (h as f32 * 0.10) as usize;
    let mut dark = 0u32;
    let mut total = 0u32;
    for y in 0..h {
        for x in 0..w {
            if x < bx || x >= w - bx || y < by || y >= h - by {
                let p = rgb.get_pixel(x as u32, y as u32);
                if (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0 < 30.0 {
                    dark += 1;
                }
                total += 1;
            }
        }
    }
    if total == 0 {
        return 0.0;
    }
    dark as f32 / total as f32
}

fn sky_background_score(rgb: &RgbImage) -> f32 {
    let w = rgb.width() as usize;
    let h = rgb.height() as usize;
    let th = (h as f32 * 0.25) as usize;
    let mut blue = 0u32;
    let mut total = 0u32;
    for y in 0..th {
        for x in 0..w {
            let p = rgb.get_pixel(x as u32, y as u32);
            let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
            if b > r + 20.0 && b > g + 10.0 && b > 100.0 {
                blue += 1;
            }
            total += 1;
        }
    }
    if total == 0 {
        return 0.0;
    }
    blue as f32 / total as f32
}

// 3×3 local std pada brightness, area tengah gambar, hanya piksel kulit.
fn skin_smoothness_score(rgb: &RgbImage) -> f32 {
    let w = rgb.width() as usize;
    let h = rgb.height() as usize;
    let cx = w / 2;
    let cy = h / 2;
    let rx = w / 4;
    let ry = h / 4;
    let mut smooth = 0u32;
    let mut skin = 0u32;

    let y_start = cy.saturating_sub(ry).max(1);
    let y_end = (cy + ry).min(h - 1);
    let x_start = cx.saturating_sub(rx).max(1);
    let x_end = (cx + rx).min(w - 1);

    for y in y_start..y_end {
        for x in x_start..x_end {
            let p = rgb.get_pixel(x as u32, y as u32);
            let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
            let brightness = (r + g + b) / 3.0;
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let sat = if mx > 1e-6 { (mx - mn) / mx } else { 0.0 };

            let is_skin = r > 60.0
                && g > 40.0
                && b > 20.0
                && r > g
                && r > b
                && (r - g).abs() < 80.0
                && r < 240.0
                && brightness < 200.0
                && sat > 0.08;

            if is_skin {
                skin += 1;
                let mut patch = [0.0f32; 9];
                let mut idx = 0usize;
                for dy in 0..3usize {
                    for dx in 0..3usize {
                        let np = rgb.get_pixel((x + dx - 1) as u32, (y + dy - 1) as u32);
                        patch[idx] = (np[0] as f32 + np[1] as f32 + np[2] as f32) / 3.0;
                        idx += 1;
                    }
                }
                let mean_p = patch.iter().sum::<f32>() / 9.0;
                let var_p = patch.iter().map(|v| (v - mean_p).powi(2)).sum::<f32>() / 9.0;
                if var_p.sqrt() < 3.5 {
                    smooth += 1;
                }
            }
        }
    }

    if skin < 100 {
        return 0.0;
    }
    smooth as f32 / skin as f32
}

/// Kombinasi studio: dark backdrop + kontras tinggi + kulit mulus.
fn studio_fingerprint(dark_bg: f32, face_bg_con: f32, skin_smooth: f32, lim: &Limits) -> bool {
    dark_bg > 0.04 && face_bg_con > lim.fp_contrast && skin_smooth > lim.fp_smooth
}

/// Crop wajah gaya Silent-Face (CropImage): skala dibatasi agar tidak keluar
/// gambar, hasil TIDAK dipaksa persegi, lalu di-resize ke size×size.
fn liveness_crop(img: &RgbImage, bbox: [f32; 4], scale: f32, size: u32) -> Option<RgbImage> {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let (bw, bh) = (bbox[2] - bbox[0], bbox[3] - bbox[1]);
    if bw < 8.0 || bh < 8.0 || iw < 2.0 || ih < 2.0 {
        return None;
    }
    let s = ((ih - 1.0) / bh).min((iw - 1.0) / bw).min(scale);
    let (nw, nh) = (bw * s, bh * s);
    let (cx, cy) = ((bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0);

    let x1 = (cx - nw / 2.0).max(0.0);
    let y1 = (cy - nh / 2.0).max(0.0);
    let x2 = (cx + nw / 2.0).min(iw - 1.0);
    let y2 = (cy + nh / 2.0).min(ih - 1.0);

    let (x1u, y1u) = (x1 as u32, y1 as u32);
    let cw = ((x2 - x1) as u32 + 1).clamp(1, img.width() - x1u);
    let ch = ((y2 - y1) as u32 + 1).clamp(1, img.height() - y1u);

    let region = imageops::crop_imm(img, x1u, y1u, cw, ch).to_image();
    Some(imageops::resize(&region, size, size, FilterType::Triangle))
}

/// Mengembalikan P(real) dari silent_face.onnx.
/// Praproses WAJIB: crop wajah, urutan BGR, nilai 0–255 (TANPA dibagi 255).
fn check_liveness(
    session: &mut Session,
    img: &DynamicImage,
    bbox: [f32; 4],
) -> anyhow::Result<f32> {
    let rgb = img.to_rgb8();
    let face = liveness_crop(&rgb, bbox, LIVENESS_CROP_SCALE, LIVENESS_INPUT)
        .ok_or_else(|| anyhow::anyhow!("bbox wajah tidak valid untuk liveness"))?;

    let n = LIVENESS_INPUT as usize;
    let mut data = vec![0f32; 3 * n * n];
    for (x, y, p) in face.enumerate_pixels() {
        let i = y as usize * n + x as usize;
        data[i] = p[2] as f32; // B
        data[n * n + i] = p[1] as f32; // G
        data[2 * n * n + i] = p[0] as f32; // R
    }
    let ort_tensor = Tensor::from_array(([1usize, 3, n, n], data))?;
    let outputs = session.run(ort::inputs!["input" => ort_tensor])?;
    let (_, scores) = outputs["output"].try_extract_tensor::<f32>()?;
    let raw: Vec<f32> = scores.iter().copied().collect();
    if raw.len() <= LIVENESS_REAL_IDX {
        anyhow::bail!(
            "Output silent_face tidak punya indeks {}",
            LIVENESS_REAL_IDX
        );
    }
    let max = raw.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let exp: Vec<f32> = raw.iter().map(|x| (x - max).exp()).collect();
    let sum: f32 = exp.iter().sum();
    Ok(exp[LIVENESS_REAL_IDX] / sum)
}

pub struct LivenessReport {
    pub model_score: f32,
    pub texture_var: f32,
    pub glare_ratio: f32,
    pub moire_ratio: f32,
    pub lap_variance: f32,
    pub channel_corr: f32,
    pub chroma_aber: f32,
    pub sat_uniformity: f32,
    pub bg_uniformity: f32,
    pub lighting_sym: f32,
    pub noise_level: f32,
    pub face_bg_contrast: f32,
    pub bg_noise: f32,
    pub dark_bg: f32,
    pub sky_bg: f32,
    pub skin_smooth: f32,
    pub final_score: f32,
    pub is_real: bool,
    pub reject_reason: Option<&'static str>,
}

pub fn combined_liveness(
    session: &mut Session,
    img: &DynamicImage,
    face_bbox: [f32; 4], // x1, y1, x2, y2 pada gambar ASLI
) -> anyhow::Result<LivenessReport> {
    // Pola layar harus diukur pada gambar ASLI (sebelum downscale)
    let screen_fft = screen_fft_peak(img, face_bbox);

    // ── Downscale + skala bbox ────────────────────────────────────────────────
    let (ow, oh) = (img.width(), img.height());
    if ow < 16 || oh < 16 {
        anyhow::bail!("Gambar terlalu kecil ({ow}x{oh})");
    }
    let longest = ow.max(oh);
    let (img, k) = if longest > MAX_SIDE {
        let k = MAX_SIDE as f32 / longest as f32;
        let nw = ((ow as f32 * k).round() as u32).max(16);
        let nh = ((oh as f32 * k).round() as u32).max(16);
        (img.resize_exact(nw, nh, FilterType::Triangle), k)
    } else {
        (img.clone(), 1.0)
    };
    let bbox = [
        face_bbox[0] * k,
        face_bbox[1] * k,
        face_bbox[2] * k,
        face_bbox[3] * k,
    ];

    let gray = img.to_luma8();
    let rgb = img.to_rgb8();

    // ── Hitung fitur ──────────────────────────────────────────────────────────
    // [FIX] bbox (sudah diskalakan bersama gambar) dipakai untuk crop wajah.
    let model_score = check_liveness(session, &img, bbox)?;
    let texture_var = texture_variance_check(&gray);
    let glare_ratio = screen_glare_score(&rgb);
    let moire_ratio = moire_score(&gray);
    let lap_var = laplacian_variance(&gray);
    let channel_corr = channel_correlation_score(&rgb);
    let chroma_aber = chromatic_aberration_score(&rgb);
    let sat_uni = saturation_uniformity_score(&rgb);
    let bg_uni = background_uniformity_score(&rgb);
    let lighting_sym = lighting_symmetry_score(&gray);
    let noise_lvl = noise_level_score(&gray);
    let face_bg_con = face_bg_contrast_bbox(&gray, bbox).unwrap_or(0.0);
    // f32::MAX = tidak bisa diukur → tidak dihukum
    let bg_noise = background_noise_bbox(&gray, bbox).unwrap_or(f32::MAX);
    let dark_bg = dark_background_score(&rgb);
    let sky_bg = sky_background_score(&rgb);
    let skin_smooth = skin_smoothness_score(&rgb);
    let (screen_frame, bezel_sides) = screen_bezel_detect(&gray, bbox);
    tracing::info!(screen_frame, bezel_sides, ?screen_fft, "Screen detection");

    tracing::info!(
        model_score,
        texture_var,
        glare_ratio,
        moire_ratio,
        lap_var,
        channel_corr,
        chroma_aber,
        sat_uni,
        bg_uni,
        lighting_sym,
        noise_lvl,
        face_bg_con,
        bg_noise,
        dark_bg,
        sky_bg,
        skin_smooth,
        "Liveness analysis detail"
    );

    macro_rules! report {
        ($score:expr, $real:expr, $reason:expr) => {
            LivenessReport {
                model_score,
                texture_var,
                glare_ratio,
                moire_ratio,
                lap_variance: lap_var,
                channel_corr,
                chroma_aber,
                sat_uniformity: sat_uni,
                bg_uniformity: bg_uni,
                lighting_sym,
                noise_level: noise_lvl,
                face_bg_contrast: face_bg_con,
                bg_noise,
                dark_bg,
                sky_bg,
                skin_smooth,
                final_score: $score,
                is_real: $real,
                reject_reason: $reason,
            }
        };
    }
    macro_rules! hard_reject {
        ($reason:expr) => {
            return Ok(report!(0.0, false, Some($reason)))
        };
    }

    // ── Aturan reject ─────────────────────────────────────────────────────────
    // LEGACY_STRICT = true  → ambang lama, semua aturan selalu hard reject.
    // LEGACY_STRICT = false → ambang longgar; aturan "style" hanya jika model ragu.
    let lim = if LEGACY_STRICT { &LEGACY } else { &RELAXED };

    // TIER 1: sinyal kuat (selalu aktif)
    if model_score < 0.15 {
        hard_reject!("model confidence sangat rendah");
    }
    if DETECT_SCREEN_BEZEL && screen_frame {
        hard_reject!("bingkai layar terdeteksi (foto dari layar)");
    }
    if DETECT_SCREEN_MOIRE && screen_fft.map_or(false, |v| v > SCREEN_FFT_PEAK_MAX) {
        hard_reject!("pola piksel/moire layar terdeteksi (foto dari layar)");
    }
    if texture_var < lim.texture_var_min {
        hard_reject!("texture terlalu flat");
    }
    if glare_ratio > lim.glare_max {
        hard_reject!("glare layar terdeteksi");
    }
    if moire_ratio > lim.moire_max {
        hard_reject!("pola moire terdeteksi");
    }
    if channel_corr > lim.corr_max {
        hard_reject!("channel RGB terlalu berkorelasi");
    }
    if sat_uni < lim.sat_uni_min {
        hard_reject!("saturasi terlalu uniform");
    }

    // Latar terlalu mulus (backdrop studio / render AI)
    if STRICT_SYNTHETIC_BG && bg_noise < BG_NOISE_MIN {
        hard_reject!("latar terlalu mulus tanpa noise (backdrop studio / AI)");
    }

    // TIER 2: aturan "style"
    if LEGACY_STRICT || model_score < MODEL_CONFIDENT {
        if bg_uni < lim.bg_uni_min {
            hard_reject!("background terlalu uniform (foto studio)");
        }
        if lighting_sym < lim.sym_min {
            hard_reject!("pencahayaan terlalu simetris (foto studio)");
        }
        if noise_lvl < lim.noise_min {
            hard_reject!("noise terlalu rendah (foto processed/professional)");
        }
        if dark_bg > lim.dark_max {
            hard_reject!("background gelap artifisial terdeteksi");
        }
        if sky_bg > lim.sky_max {
            hard_reject!("background langit terdeteksi");
        }
        if face_bg_con > lim.contrast_max {
            hard_reject!("kontras wajah-background terlalu tinggi (studio/AI backdrop)");
        }
        if skin_smooth > lim.smooth_max {
            hard_reject!("kulit terlalu mulus (AI-generated / heavily retouched)");
        }
        if studio_fingerprint(dark_bg, face_bg_con, skin_smooth, lim) {
            hard_reject!("kombinasi studio: dark backdrop + kontras tinggi + kulit mulus");
        }
    }

    // ── TIER 3: skor lunak berbobot (titik awal, kalibrasi dengan data) ───────
    let texture_score = (texture_var / 1500.0).min(1.0);
    let glare_score = 1.0 - (glare_ratio / 0.25).min(1.0);
    let moire_score_norm = 1.0 - (moire_ratio / 0.30).min(1.0);
    let lap_score = (lap_var / 1500.0).min(1.0);
    let corr_score = 1.0 - channel_corr.min(1.0);
    let sat_score = (sat_uni / 0.03).min(1.0);
    let bg_score = (bg_uni / 500.0).min(1.0);
    let sym_score = (lighting_sym / 15.0).min(1.0);
    let noise_score = (noise_lvl / 2.5).min(1.0);
    let contrast_score = 1.0 - ((face_bg_con - 40.0) / 40.0).clamp(0.0, 1.0); // penalti mulai 40
    let dark_bg_score = 1.0 - (dark_bg / 0.85).min(1.0);
    let sky_score = 1.0 - (sky_bg / 0.70).min(1.0);
    let smooth_score = 1.0 - ((skin_smooth - 0.85) / 0.15).clamp(0.0, 1.0);
    let bg_noise_score = (bg_noise / 1.5).min(1.0);

    // Total bobot = 1.00
    let final_score = model_score * 0.45
        + texture_score * 0.08
        + lap_score * 0.07
        + noise_score * 0.07
        + corr_score * 0.05
        + contrast_score * 0.05
        + smooth_score * 0.05
        + bg_noise_score * 0.08
        + bg_score * 0.02
        + dark_bg_score * 0.02
        + sym_score * 0.02
        + sky_score * 0.01
        + sat_score * 0.02
        + glare_score * 0.005
        + moire_score_norm * 0.005;

    Ok(report!(final_score, final_score >= FINAL_THRESHOLD, None))
}
