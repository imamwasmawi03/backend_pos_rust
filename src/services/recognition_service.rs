// src/services/recognition_service.rs
use axum::http::StatusCode;
use sea_orm::DatabaseConnection;

use crate::dtos::dto_app_state::AppState;
use crate::dtos::dto_recognition::{EnrollRes, VerifyRes};
use crate::helpers::recognition::{cosine_similarity, db_err, embed_async, ApiError, THRESHOLD};
use crate::repositories::recognition_repository::RecognitionRepository;

pub type ImageData = Vec<u8>;

pub struct RecognitionService;

impl RecognitionService {
    /// Hitung embedding dari gambar lalu simpan (timpa jika sudah ada).
    pub async fn enroll(
        state: &AppState,
        employee_id: String,
        image: ImageData,
    ) -> Result<EnrollRes, ApiError> {
        let embedding = embed_async(state, image).await?;

        RecognitionRepository::upsert(&state.db, &employee_id, &embedding)
            .await
            .map_err(db_err)?;

        Ok(EnrollRes {
            success: true,
            employee_id,
        })
    }

    /// Bandingkan gambar baru dengan embedding yang sudah di-enroll.
    pub async fn verify(
        state: &AppState,
        employee_id: &str,
        image: ImageData,
    ) -> Result<VerifyRes, ApiError> {
        let reference = RecognitionRepository::find_by_employee_id(&state.db, employee_id)
            .await
            .map_err(db_err)?
            .ok_or((StatusCode::NOT_FOUND, "Pegawai belum enroll".to_string()))?;

        let probe = embed_async(state, image).await?;
        if reference.len() != probe.len() {
            return Err((
                StatusCode::CONFLICT,
                "Dimensi embedding berbeda dengan data enroll, silakan enroll ulang".to_string(),
            ));
        }

        let similarity = cosine_similarity(&reference, &probe);
        Ok(VerifyRes {
            matched: similarity >= THRESHOLD,
            similarity,
            threshold: THRESHOLD,
        })
    }

    /// Hapus data wajah pegawai.
    pub async fn remove(db: &DatabaseConnection, employee_id: &str) -> Result<(), ApiError> {
        let affected = RecognitionRepository::delete_by_employee_id(db, employee_id)
            .await
            .map_err(db_err)?;

        if affected == 0 {
            return Err((
                StatusCode::NOT_FOUND,
                "Data wajah pegawai tidak ditemukan".to_string(),
            ));
        }
        Ok(())
    }
}
