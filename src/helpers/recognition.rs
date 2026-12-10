use std::sync::Mutex;

use axum::{extract::Multipart, http::StatusCode};
use image::{
    imageops::{self, FilterType},
    Rgb, RgbImage,
};
use ort::{session::Session, value::Tensor};

use crate::dtos::dto_app_state::AppState;

// ---------- Konstanta ArcFace ----------
const INPUT_SIZE: u32 = 112; // ArcFace: 112x112
const EMBEDDING_SIZE: usize = 512; // ArcFace: 512-dim

/// Cosine similarity untuk ArcFace (w600k_r50) dengan wajah ter-align.
/// Umumnya 0.3 - 0.5. Kalibrasi dengan data nyata Anda.
pub const THRESHOLD: f32 = 0.75;

/// true  -> model input [1, 3, 112, 112] (NCHW, InsightFace standar)
/// false -> model input [1, 112, 112, 3] (NHWC)
const ARCFACE_NCHW: bool = true;

// ---------- Konstanta SCRFD (det_10g.onnx) ----------
const DET_SIZE: u32 = 640;
const DET_THRESH: f32 = 0.5;
const NMS_THRESH: f32 = 0.4;
const STRIDES: [u32; 3] = [8, 16, 32];
const NUM_ANCHORS: usize = 2;

/// Template 5 landmark ArcFace pada gambar 112x112
/// (mata kiri, mata kanan, hidung, mulut kiri, mulut kanan)
const ARCFACE_DST: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

pub type ApiError = (StatusCode, String);

// ---------- Deteksi wajah (SCRFD) ----------

struct Face {
    bbox: [f32; 4], // x1, y1, x2, y2 (koordinat gambar asli)
    score: f32,
    kps: [[f32; 2]; 5], // 5 landmark (koordinat gambar asli)
}

impl Face {
    fn area(&self) -> f32 {
        (self.bbox[2] - self.bbox[0]).max(0.0) * (self.bbox[3] - self.bbox[1]).max(0.0)
    }
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let x1 = a[0].max(b[0]);
    let y1 = a[1].max(b[1]);
    let x2 = a[2].min(b[2]);
    let y2 = a[3].min(b[3]);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let area_a = (a[2] - a[0]).max(0.0) * (a[3] - a[1]).max(0.0);
    let area_b = (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0);
    let union = area_a + area_b - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

fn nms(mut faces: Vec<Face>) -> Vec<Face> {
    faces.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut keep: Vec<Face> = Vec::new();
    for f in faces {
        if keep.iter().all(|k| iou(&k.bbox, &f.bbox) <= NMS_THRESH) {
            keep.push(f);
        }
    }
    keep
}

/// Deteksi wajah terbesar pada gambar. Mengembalikan bbox + 5 landmark,
/// atau `None` jika tidak ada wajah (error hanya untuk kegagalan inferensi).
fn detect_best_face(session: &Mutex<Session>, img: &RgbImage) -> anyhow::Result<Option<Face>> {
    let (w, h) = img.dimensions();

    // Letterbox: skala proporsional, taruh di pojok kiri-atas, sisanya padding 0
    let scale = (DET_SIZE as f32 / w as f32).min(DET_SIZE as f32 / h as f32);
    let nw = ((w as f32 * scale).round() as u32).clamp(1, DET_SIZE);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, DET_SIZE);
    let resized = imageops::resize(img, nw, nh, FilterType::Triangle);

    let ds = DET_SIZE as usize;
    // SCRFD: NCHW, RGB, (x - 127.5) / 128
    let mut data = vec![(0.0 - 127.5) / 128.0; 3 * ds * ds];
    for (x, y, p) in resized.enumerate_pixels() {
        for c in 0..3 {
            data[c * ds * ds + y as usize * ds + x as usize] = (p[c] as f32 - 127.5) / 128.0;
        }
    }
    let input = Tensor::from_array(([1usize, 3, ds, ds], data))?;

    // 9 output: [score x3 | bbox x3 | kps x3] untuk stride 8, 16, 32
    let outs: Vec<Vec<f32>> = {
        let mut sess = session
            .lock()
            .map_err(|_| anyhow::anyhow!("scrfd session lock poisoned"))?;
        let outputs = sess.run(ort::inputs![input])?;
        if outputs.len() < 9 {
            anyhow::bail!(
                "model detektor harus punya 9 output (det_10g.onnx), ditemukan {}",
                outputs.len()
            );
        }
        let mut v = Vec::with_capacity(9);
        for i in 0..9 {
            let (_, raw) = outputs[i].try_extract_tensor::<f32>()?;
            v.push(raw.to_vec());
        }
        v
    };

    let mut faces: Vec<Face> = Vec::new();
    for (idx, &stride) in STRIDES.iter().enumerate() {
        let scores = &outs[idx];
        let bbox = &outs[idx + 3];
        let kps = &outs[idx + 6];

        let fw = (DET_SIZE / stride) as usize;
        let n = fw * fw * NUM_ANCHORS;
        if scores.len() < n || bbox.len() < n * 4 || kps.len() < n * 10 {
            anyhow::bail!("ukuran output detektor tidak sesuai (stride {stride})");
        }
        let st = stride as f32;

        for i in 0..n {
            let score = scores[i];
            if score < DET_THRESH {
                continue;
            }
            let cell = i / NUM_ANCHORS;
            let cx = (cell % fw) as f32 * st;
            let cy = (cell / fw) as f32 * st;

            let b = &bbox[i * 4..i * 4 + 4];
            let bb = [
                (cx - b[0] * st) / scale,
                (cy - b[1] * st) / scale,
                (cx + b[2] * st) / scale,
                (cy + b[3] * st) / scale,
            ];

            let mut lm = [[0f32; 2]; 5];
            for k in 0..5 {
                lm[k] = [
                    (cx + kps[i * 10 + 2 * k] * st) / scale,
                    (cy + kps[i * 10 + 2 * k + 1] * st) / scale,
                ];
            }
            faces.push(Face {
                bbox: bb,
                score,
                kps: lm,
            });
        }
    }

    Ok(nms(faces).into_iter().max_by(|a, b| {
        a.area()
            .partial_cmp(&b.area())
            .unwrap_or(std::cmp::Ordering::Equal)
    }))
}

/// Versi yang menganggap "tidak ada wajah" sebagai error (dipakai enroll/verify).
fn detect_face(session: &Mutex<Session>, img: &RgbImage) -> anyhow::Result<Face> {
    detect_best_face(session, img)?.ok_or_else(|| anyhow::anyhow!("wajah tidak terdeteksi"))
}

// ---------- Alignment ----------

/// Estimasi similarity transform (skala + rotasi + translasi) dari landmark
/// terdeteksi ke template ArcFace. Hasil: (a, b, tx, ty) dengan
/// x' = a*x - b*y + tx ; y' = b*x + a*y + ty
fn estimate_similarity(src: &[[f32; 2]; 5]) -> anyhow::Result<(f32, f32, f32, f32)> {
    let n = 5.0f32;
    let (mut msx, mut msy, mut mdx, mut mdy) = (0f32, 0f32, 0f32, 0f32);
    for i in 0..5 {
        msx += src[i][0];
        msy += src[i][1];
        mdx += ARCFACE_DST[i][0];
        mdy += ARCFACE_DST[i][1];
    }
    msx /= n;
    msy /= n;
    mdx /= n;
    mdy /= n;

    let (mut num_a, mut num_b, mut den) = (0f32, 0f32, 0f32);
    for i in 0..5 {
        let sx = src[i][0] - msx;
        let sy = src[i][1] - msy;
        let dx = ARCFACE_DST[i][0] - mdx;
        let dy = ARCFACE_DST[i][1] - mdy;
        num_a += sx * dx + sy * dy;
        num_b += sx * dy - sy * dx;
        den += sx * sx + sy * sy;
    }
    if den <= f32::EPSILON {
        anyhow::bail!("landmark wajah tidak valid");
    }
    let a = num_a / den;
    let b = num_b / den;
    let tx = mdx - (a * msx - b * msy);
    let ty = mdy - (b * msx + a * msy);
    Ok((a, b, tx, ty))
}

/// Sampling bilinear; di luar gambar -> hitam (sama seperti warpAffine border 0)
fn sample_bilinear(img: &RgbImage, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = img.dimensions();
    if x < 0.0 || y < 0.0 || x > (w - 1) as f32 || y > (h - 1) as f32 {
        return [0.0; 3];
    }
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let p00 = img.get_pixel(x0, y0);
    let p10 = img.get_pixel(x1, y0);
    let p01 = img.get_pixel(x0, y1);
    let p11 = img.get_pixel(x1, y1);

    let mut out = [0f32; 3];
    for c in 0..3 {
        let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
        let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
        out[c] = top * (1.0 - fy) + bot * fy;
    }
    out
}

/// Crop + align wajah ke 112x112 sesuai template ArcFace.
fn align_face(img: &RgbImage, face: &Face) -> anyhow::Result<RgbImage> {
    let (a, b, tx, ty) = estimate_similarity(&face.kps)?;
    let det = a * a + b * b;
    if det <= f32::EPSILON {
        anyhow::bail!("transformasi alignment tidak valid");
    }

    let mut out = RgbImage::new(INPUT_SIZE, INPUT_SIZE);
    for v in 0..INPUT_SIZE {
        for u in 0..INPUT_SIZE {
            // Inverse mapping: titik output (u, v) -> titik di gambar sumber
            let px = u as f32 - tx;
            let py = v as f32 - ty;
            let sx = (a * px + b * py) / det;
            let sy = (-b * px + a * py) / det;

            let c = sample_bilinear(img, sx, sy);
            out.put_pixel(
                u,
                v,
                Rgb([
                    c[0].round().clamp(0.0, 255.0) as u8,
                    c[1].round().clamp(0.0, 255.0) as u8,
                    c[2].round().clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
    Ok(out)
}

// ---------- ArcFace (ort): wajah ter-align -> embedding ----------

fn embed(
    det_session: &Mutex<Session>,
    arc_session: &Mutex<Session>,
    bytes: &[u8],
) -> anyhow::Result<Vec<f32>> {
    let img = image::load_from_memory(bytes)?.to_rgb8();

    // 1) deteksi  2) align ke 112x112
    let face = detect_face(det_session, &img)?;
    let aligned = align_face(&img, &face)?;

    // 3) tensor ArcFace. InsightFace: RGB, (x - 127.5) / 127.5
    let s = INPUT_SIZE as usize;
    let mut data = vec![0f32; 3 * s * s];
    for (x, y, p) in aligned.enumerate_pixels() {
        let (x, y) = (x as usize, y as usize);
        for c in 0..3 {
            let val = (p[c] as f32 - 127.5) / 127.5;
            if ARCFACE_NCHW {
                data[c * s * s + y * s + x] = val;
            } else {
                data[(y * s + x) * 3 + c] = val;
            }
        }
    }
    let shape = if ARCFACE_NCHW {
        [1usize, 3, s, s]
    } else {
        [1usize, s, s, 3]
    };
    let input = Tensor::from_array((shape, data))?;

    let v: Vec<f32> = {
        let mut session = arc_session
            .lock()
            .map_err(|_| anyhow::anyhow!("ort session lock poisoned"))?;

        let outputs = session.run(ort::inputs![input])?;
        let (_, raw) = outputs[0].try_extract_tensor::<f32>()?;
        raw.to_vec()
    };

    if v.len() != EMBEDDING_SIZE {
        anyhow::bail!("dimensi embedding {} != {}", v.len(), EMBEDDING_SIZE);
    }

    // L2 normalisasi → cosine similarity = dot product
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    Ok(if norm == 0.0 {
        v
    } else {
        v.iter().map(|x| x / norm).collect()
    })
}

// ---------- API publik untuk handler ----------

/// Bounding box wajah dalam piksel gambar asli.
#[derive(Debug, Clone, Copy)]
pub struct FaceBox {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub score: f32,
}

/// Deteksi wajah terbesar (SCRFD). `Ok(None)` = tidak ada wajah,
/// `Err` = inferensi gagal. Fungsi ini sinkron/CPU-bound → panggil lewat
/// `spawn_blocking`.
pub fn detect_face_box(
    det_session: &Mutex<Session>,
    img: &image::DynamicImage,
) -> anyhow::Result<Option<FaceBox>> {
    let rgb = img.to_rgb8();
    Ok(detect_best_face(det_session, &rgb)?.map(|f| FaceBox {
        x1: f.bbox[0],
        y1: f.bbox[1],
        x2: f.bbox[2],
        y2: f.bbox[3],
        score: f.score,
    }))
}

/// Karena sudah L2-normalized, cosine similarity = dot product
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| x * y)
        .sum::<f32>()
        .clamp(-1.0, 1.0)
}

/// Inferensi CPU-bound → jalankan di thread blocking
pub async fn embed_async(state: &AppState, bytes: Vec<u8>) -> Result<Vec<f32>, ApiError> {
    let det = state.scrfd_session.clone();
    let arc = state.arcface_session.clone();
    tokio::task::spawn_blocking(move || embed(&det, &arc, &bytes))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("Gagal memproses wajah: {e}"),
            )
        })
}

pub fn db_err(e: String) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("Database error: {e}"),
    )
}

/// Baca form multipart: employee_id + image
pub async fn read_form(mut mp: Multipart) -> Result<(String, Vec<u8>), ApiError> {
    let bad = |m: &str| (StatusCode::BAD_REQUEST, m.to_string());
    let (mut id, mut image) = (None, None);

    while let Some(field) = mp.next_field().await.map_err(|e| bad(&e.to_string()))? {
        match field.name().unwrap_or("") {
            "employee_id" => id = Some(field.text().await.map_err(|e| bad(&e.to_string()))?),
            "image" => {
                image = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|e| bad(&e.to_string()))?
                        .to_vec(),
                )
            }
            _ => {}
        }
    }
    Ok((
        id.ok_or_else(|| bad("employee_id wajib diisi"))?,
        image.ok_or_else(|| bad("image wajib diisi"))?,
    ))
}
