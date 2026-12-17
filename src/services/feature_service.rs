use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::dtos::dto_feature as dto;
use crate::repositories::feature_repository::FeatureRepository;
use crate::repositories::subscription_repository::SubscriptionRepository;

crate::feature_error! {
    pub enum FeatureError {
        Validation,
        NotFound,
        Conflict,
        Internal,
    }
}

/// Normalisasi kode fitur: huruf kecil, hanya alfanumerik/`_`/`-`.
fn normalize_code(raw: &str) -> Option<String> {
    let code = raw.trim().to_ascii_lowercase();
    if code.len() < 2 || code.len() > 50 {
        return None;
    }
    if !code
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(code)
}

fn internal(context: &'static str) -> impl Fn(String) -> FeatureError {
    move |e| {
        tracing::error!("{} failed: {}", context, e);
        FeatureError::Internal(e)
    }
}

pub struct FeatureService;

impl FeatureService {
    // ==================== KATALOG FITUR ====================

    pub async fn list_features(
        db: &DatabaseConnection,
        params: &dto::FeatureQueryParams,
    ) -> Result<Vec<dto::FeatureItem>, FeatureError> {
        FeatureRepository::list_features(db, params)
            .await
            .map_err(internal("List features"))
    }

    pub async fn create_feature(
        db: &DatabaseConnection,
        payload: &dto::CreateFeatureDto,
    ) -> Result<dto::FeatureItem, FeatureError> {
        payload.validate()?;

        let code = normalize_code(&payload.code).ok_or_else(|| {
            FeatureError::Validation(
                "Validasi gagal: kode fitur harus 2-50 karakter dan hanya boleh berisi huruf, angka, '-' atau '_'".to_string(),
            )
        })?;

        let exists = FeatureRepository::code_exists(db, &code)
            .await
            .map_err(internal("Check feature code"))?;
        if exists {
            return Err(FeatureError::Conflict(format!(
                "Kode fitur '{}' sudah digunakan",
                code
            )));
        }

        FeatureRepository::create_feature(db, payload, &code)
            .await
            .map_err(internal("Create feature"))
    }

    pub async fn update_feature(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto::UpdateFeatureDto,
    ) -> Result<dto::FeatureItem, FeatureError> {
        payload.validate()?;

        let feature = FeatureRepository::find_feature_by_id(db, id)
            .await
            .map_err(internal("Find feature"))?
            .ok_or_else(|| {
                FeatureError::NotFound(format!("Fitur dengan id {} tidak ditemukan", id))
            })?;

        FeatureRepository::update_feature(db, feature, payload)
            .await
            .map_err(internal("Update feature"))
    }

    pub async fn deactivate_feature(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<dto::FeatureItem, FeatureError> {
        let feature = FeatureRepository::find_feature_by_id(db, id)
            .await
            .map_err(internal("Find feature"))?
            .ok_or_else(|| {
                FeatureError::NotFound(format!("Fitur dengan id {} tidak ditemukan", id))
            })?;

        FeatureRepository::deactivate_feature(db, feature)
            .await
            .map_err(internal("Deactivate feature"))
    }

    // ==================== PEMETAAN FITUR KE PAKET ====================

    pub async fn get_plan_features(
        db: &DatabaseConnection,
        plan_id: i32,
    ) -> Result<dto::PlanFeatures, FeatureError> {
        FeatureRepository::get_plan_features(db, plan_id)
            .await
            .map_err(internal("Get plan features"))?
            .ok_or_else(|| {
                FeatureError::NotFound(format!("Paket dengan id {} tidak ditemukan", plan_id))
            })
    }

    /// Ganti seluruh fitur sebuah paket. Paket harus ada dan setiap
    /// `feature_id` harus menunjuk fitur yang valid.
    pub async fn update_plan_features(
        db: &DatabaseConnection,
        plan_id: i32,
        payload: &dto::UpdatePlanFeaturesDto,
    ) -> Result<dto::PlanFeatures, FeatureError> {
        payload.validate()?;

        SubscriptionRepository::find_plan_by_id(db, plan_id)
            .await
            .map_err(internal("Find subscription plan"))?
            .ok_or_else(|| {
                FeatureError::NotFound(format!("Paket dengan id {} tidak ditemukan", plan_id))
            })?;

        let mut ids: Vec<i32> = payload.features.iter().map(|f| f.feature_id).collect();
        ids.sort_unstable();
        let unique_count = {
            let mut deduped = ids.clone();
            deduped.dedup();
            deduped.len()
        };
        if unique_count != ids.len() {
            return Err(FeatureError::Validation(
                "Validasi gagal: fitur duplikat pada payload".to_string(),
            ));
        }

        let existing = FeatureRepository::existing_feature_ids(db, &ids)
            .await
            .map_err(internal("Validate feature ids"))?;

        let missing: Vec<i32> = ids
            .iter()
            .filter(|id| !existing.contains(id))
            .copied()
            .collect();
        if !missing.is_empty() {
            return Err(FeatureError::NotFound(format!(
                "Fitur dengan id {} tidak ditemukan",
                missing
                    .iter()
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }

        FeatureRepository::replace_plan_features(db, plan_id, &payload.features)
            .await
            .map_err(internal("Replace plan features"))
    }

    // ==================== FITUR AKTIF OWNER ====================

    pub async fn get_active_features(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
    ) -> Result<dto::ActiveFeatureOverview, FeatureError> {
        // Langganan melekat pada akun (owner). SUPER_ADMIN tanpa owner -> kosong.
        let Some(owner_id) = owner_id else {
            return Ok(dto::ActiveFeatureOverview {
                plan_id: None,
                plan_name: None,
                billing_cycle: None,
                period_end: None,
                features: Vec::new(),
            });
        };

        FeatureRepository::get_active_features(db, owner_id)
            .await
            .map_err(internal("Get active features"))
    }
}
