use sea_orm::{sea_query::OnConflict, ActiveValue, DatabaseConnection, DeleteResult, EntityTrait};

use entity::face_embeddings;

pub struct RecognitionRepository;

impl RecognitionRepository {
    /// Simpan embedding. Kalau employee_id sudah ada, embedding lama diganti.
    pub async fn upsert(
        db: &DatabaseConnection,
        employee_id: &str,
        embedding: &[f32],
    ) -> Result<(), String> {
        let json = serde_json::to_string(embedding).map_err(|e| e.to_string())?;

        let model = face_embeddings::ActiveModel {
            employee_id: ActiveValue::Set(employee_id.to_string()),
            embedding: ActiveValue::Set(json),
        };

        face_embeddings::Entity::insert(model)
            .on_conflict(
                OnConflict::column(face_embeddings::Column::EmployeeId)
                    .update_column(face_embeddings::Column::Embedding)
                    .to_owned(),
            )
            .exec_without_returning(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Ambil embedding milik pegawai. `None` kalau belum enroll.
    pub async fn find_by_employee_id(
        db: &DatabaseConnection,
        employee_id: &str,
    ) -> Result<Option<Vec<f32>>, String> {
        let row = face_embeddings::Entity::find_by_id(employee_id.to_string())
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        match row {
            None => Ok(None),
            Some(r) => {
                let embedding: Vec<f32> =
                    serde_json::from_str(&r.embedding).map_err(|e| e.to_string())?;
                Ok(Some(embedding))
            }
        }
    }

    /// Hapus data wajah pegawai. Mengembalikan jumlah baris yang terhapus.
    pub async fn delete_by_employee_id(
        db: &DatabaseConnection,
        employee_id: &str,
    ) -> Result<u64, String> {
        let result: DeleteResult = face_embeddings::Entity::delete_by_id(employee_id.to_string())
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(result.rows_affected)
    }
}
