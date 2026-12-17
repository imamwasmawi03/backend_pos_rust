use std::sync::Arc;

use axum::{
    extract::{Multipart, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use bytes::Bytes;

use crate::dtos::dto_face::FaceUploadDto;
use crate::dtos::{dto_app_state::AppState, dto_face};
use crate::helpers::recognition::detect_face_box;
use crate::helpers::spoof::{combined_liveness, predict_anti_spoof, AntiSpoofOutput};
use crate::helpers::upload::process_image;

// ── Helper ────────────────────────────────────────────────────────────────────

fn resp(
    status: StatusCode,
    ok: &str,
    message: impl Into<String>,
    is_real: bool,
) -> (StatusCode, Json<dto_face::ResponseOutput>) {
    (
        status,
        Json(dto_face::ResponseOutput {
            status: ok.into(),
            message: message.into(),
            is_real,
        }),
    )
}

async fn remove_upload(saved_filename: &str, ctx: &str) {
    let path = crate::config::paths::upload_dir().join(saved_filename);
    if let Err(e) = tokio::fs::remove_file(&path).await {
        tracing::warn!(path = %path.display(), error=%e, "Gagal hapus file ({ctx})");
    }
}

/// Set env LIVENESS_DEBUG=1 untuk mengembalikan detail fitur ke klien (dev/test saja).
fn debug_enabled() -> bool {
    std::env::var("LIVENESS_DEBUG").is_ok()
}

// ═════════════════════════════════════════════════════════════════════════════
// HANDLER
// ═════════════════════════════════════════════════════════════════════════════

#[utoipa::path(
    post,
    path = "/api/web/face-anti-spoofing",
    request_body(
        content = inline(FaceUploadDto),
        content_type = "multipart/form-data",
        description = "Upload file gambar wajah"
    ),
    security(("bearer_auth" = []),),
    responses(
        (status = 200, description = "Liveness check success",  body = dto_face::ResponseOutput),
        (status = 400, description = "Validation error / wajah tidak terdeteksi", body = dto_face::ResponseOutput),
        (status = 500, description = "Internal server error",   body = dto_face::ResponseOutput),
    ),
    tag = "Face Anti Spoofing",
)]
pub async fn face_anti_spoofing(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    // ── Baca multipart ────────────────────────────────────────────────────────
    let mut file_bytes: Option<Bytes> = None;
    let mut filename: Option<String> = None;
    let mut mime: Option<String> = None;

    while let Some(field) = multipart.next_field().await.unwrap_or(None) {
        if field.name().unwrap_or("") == "file" {
            filename = field.file_name().map(|s| s.to_string());
            mime = field.content_type().map(|s| s.to_string());
            match field.bytes().await {
                Ok(b) => file_bytes = Some(b),
                Err(e) => {
                    return resp(
                        StatusCode::BAD_REQUEST,
                        "error",
                        format!("Gagal membaca file: {e}"),
                        false,
                    );
                }
            }
        }
    }

    let image_bytes = match file_bytes {
        Some(b) => b,
        None => {
            return resp(
                StatusCode::BAD_REQUEST,
                "error",
                "Field 'file' tidak ditemukan",
                false,
            );
        }
    };

    // ── Validasi ukuran ───────────────────────────────────────────────────────
    const MAX_SIZE: usize = 5 * 1024 * 1024;
    if image_bytes.len() > MAX_SIZE {
        return resp(
            StatusCode::BAD_REQUEST,
            "error",
            format!(
                "Ukuran file terlalu besar ({:.2} MB). Maksimal 5 MB.",
                image_bytes.len() as f64 / (1024.0 * 1024.0)
            ),
            false,
        );
    }

    // ── Simpan file sementara ─────────────────────────────────────────────────
    let filename = filename.unwrap_or_else(|| format!("face_{}.jpg", uuid::Uuid::new_v4()));
    let mime = mime.unwrap_or_else(|| "image/jpeg".into());

    let saved_filename = match process_image(image_bytes.clone(), filename, mime).await {
        Ok(name) => name,
        Err(e) => {
            return resp(
                StatusCode::BAD_REQUEST,
                "error",
                format!("Upload gagal: {e}"),
                false,
            );
        }
    };

    tracing::info!(saved_filename, "File berhasil diupload");

    // ── Decode gambar (di blocking thread) ────────────────────────────────────
    let decode_bytes = image_bytes.clone();
    let decoded = tokio::task::spawn_blocking(move || image::load_from_memory(&decode_bytes)).await;

    let img = match decoded {
        Ok(Ok(i)) => Arc::new(i),
        Ok(Err(e)) => {
            remove_upload(&saved_filename, "image invalid").await;
            return resp(
                StatusCode::BAD_REQUEST,
                "error",
                format!("Gambar tidak valid: {e}"),
                false,
            );
        }
        Err(e) => {
            remove_upload(&saved_filename, "decode task gagal").await;
            return resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "error",
                format!("Decode gagal: {e}"),
                false,
            );
        }
    };

    // ════════════════════════════════════════════════════════════════════════
    // LAYER 1 — Anti-Spoof (fail-closed). Mengembalikan juga bbox wajah
    // agar Layer 2 memakai bbox yang sama.
    // ════════════════════════════════════════════════════════════════════════
    type L1 = Result<(AntiSpoofOutput, [f32; 4]), (StatusCode, String)>;

    let layer1: L1 = {
        let det_session = state.scrfd_session.clone();
        let as_models = state.anti_spoof_models.clone();
        let img = Arc::clone(&img);

        tokio::task::spawn_blocking(move || -> L1 {
            let face = detect_face_box(&det_session, &img)
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Deteksi wajah gagal: {e}"),
                    )
                })?
                .ok_or_else(|| {
                    (
                        StatusCode::BAD_REQUEST,
                        "Wajah tidak terdeteksi pada gambar".to_string(),
                    )
                })?;

            let bbox = [face.x1, face.y1, face.x2, face.y2];

            let mut sessions = as_models.lock().map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Model anti-spoof tidak tersedia (lock rusak)".to_string(),
                )
            })?;

            let out = predict_anti_spoof(&img, bbox, &mut sessions).map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Anti-spoof gagal: {e}"),
                )
            })?;
            Ok((out, bbox))
        })
        .await
        .unwrap_or_else(|e| {
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Task anti-spoof gagal: {e}"),
            ))
        })
    };

    let (out, face_bbox) = match layer1 {
        Ok(v) => v,
        Err((status, message)) => {
            remove_upload(&saved_filename, "anti-spoof error").await;
            tracing::warn!(%status, message, "Anti-spoof layer: gagal");
            return resp(status, "error", message, false);
        }
    };

    if !out.is_real {
        remove_upload(&saved_filename, "anti-spoof reject").await;

        let spoof_type = out.spoof_type.unwrap_or("model");
        let detail = format!(
            "SPOOF DETECTED [anti-spoof/{spoof_type}] — {} \
             (p_real: {:.4} | votes: {}/5 | lap: {:.2} | noise: {:.2} | \
             moire: {:.4} | sat: {:.2} | glare: {:.4} | file: {})",
            out.texture_reason,
            out.confidence,
            out.spoof_votes,
            out.lap_var,
            out.noise_std,
            out.moire_score,
            out.mean_sat,
            out.reflex_ratio,
            saved_filename,
        );
        tracing::info!(is_real = false, detail, "Anti-spoof layer: SPOOF");

        let client_msg = if debug_enabled() {
            detail
        } else {
            "SPOOF DETECTED".to_string()
        };
        return resp(StatusCode::OK, "success", client_msg, false);
    }

    tracing::info!(
        "Anti-spoof layer: REAL (p_real={:.4}) — lanjut ke combined_liveness",
        out.confidence
    );

    // ════════════════════════════════════════════════════════════════════════
    // LAYER 2 — Combined Liveness (di blocking thread, pakai bbox wajah)
    // ════════════════════════════════════════════════════════════════════════
    let liveness_result = {
        let ort = state.ort_session.clone();
        let img = Arc::clone(&img);
        tokio::task::spawn_blocking(move || {
            let mut session = ort
                .lock()
                .map_err(|_| anyhow::anyhow!("Lock ort_session rusak"))?;
            combined_liveness(&mut session, &img, face_bbox)
        })
        .await
        .map_err(|e| anyhow::anyhow!("Task liveness gagal: {e}"))
        .and_then(|r| r)
    };

    remove_upload(&saved_filename, "setelah inference").await;

    match liveness_result {
        Ok(report) => {
            tracing::info!(
                report.final_score,
                report.is_real,
                reject_reason = ?report.reject_reason,
                "Liveness check selesai"
            );

            // Detail lengkap selalu masuk log server.
            let detail = match report.reject_reason {
                Some(reason) => format!(
                    "SPOOF DETECTED — {reason} (final: {:.4} | model: {:.4} | file: {saved_filename})",
                    report.final_score, report.model_score,
                ),
                None => format!(
                    "{} (final: {:.4} | model: {:.4} | tex: {:.1} | lap: {:.1} | \
                     corr: {:.4} | glare: {:.4} | moire: {:.4} | sat: {:.4} | \
                     aber: {:.2} | bg: {:.1} | sym: {:.2} | noise: {:.2} | \
                     contrast: {:.2} | dark_bg: {:.2} | sky: {:.2} | smooth: {:.2} | \
                     file: {saved_filename})",
                    if report.is_real {
                        "REAL FACE"
                    } else {
                        "SPOOF DETECTED"
                    },
                    report.final_score,
                    report.model_score,
                    report.texture_var,
                    report.lap_variance,
                    report.channel_corr,
                    report.glare_ratio,
                    report.moire_ratio,
                    report.sat_uniformity,
                    report.chroma_aber,
                    report.bg_uniformity,
                    report.lighting_sym,
                    report.noise_level,
                    report.face_bg_contrast,
                    report.dark_bg,
                    report.sky_bg,
                    report.skin_smooth,
                ),
            };
            tracing::info!(detail, "Liveness detail");

            // Klien hanya menerima pesan generik, kecuali LIVENESS_DEBUG diset.
            let client_msg = if debug_enabled() {
                detail
            } else if report.is_real {
                "REAL FACE".to_string()
            } else {
                "SPOOF DETECTED".to_string()
            };

            resp(StatusCode::OK, "success", client_msg, report.is_real)
        }
        Err(e) => {
            tracing::error!("Liveness check gagal: {e:?}");
            resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "error",
                "Inference gagal",
                false,
            )
        }
    }
}
