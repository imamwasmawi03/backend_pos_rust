use chrono::Utc;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_complaint;
use crate::repositories::complaint_repository::{
    ComplaintRepository, NewComplaint, COMPLAINT_NOT_FOUND,
};
use crate::services::notification_service::NotificationService;
use crate::services::scope::{ensure_store_allowed, ScopeError};

crate::feature_error! {
    pub enum ComplaintError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for ComplaintError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => ComplaintError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Complaint scope resolution failed: {}", e);
                ComplaintError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

fn internal(context: &'static str) -> impl FnOnce(String) -> ComplaintError {
    move |e| {
        tracing::error!("{} failed: {}", context, e);
        ComplaintError::Internal("Terjadi kesalahan pada server".to_string())
    }
}

fn normalize_status(raw: &str) -> Result<String, ComplaintError> {
    let value = raw.trim().to_ascii_uppercase().replace([' ', '-'], "_");
    let canonical = match value.as_str() {
        "OPEN" | "BARU" | "NEW" => "OPEN",
        "IN_PROGRESS" | "PROSES" | "DIPROSES" => "IN_PROGRESS",
        "RESOLVED" | "SELESAI" | "DONE" => "RESOLVED",
        "CLOSED" | "DITUTUP" | "TUTUP" => "CLOSED",
        _ => {
            return Err(ComplaintError::Validation(format!(
                "Validasi gagal: status harus salah satu dari {:?}",
                dto_complaint::COMPLAINT_STATUSES
            )));
        }
    };
    Ok(canonical.to_string())
}

fn normalize_category(raw: &str) -> Result<String, ComplaintError> {
    let value = raw.trim().to_ascii_uppercase().replace([' ', '-'], "_");
    let canonical = match value.as_str() {
        "TECHNICAL" | "TEKNIS" => "TECHNICAL",
        "BILLING" | "TAGIHAN" | "PEMBAYARAN" => "BILLING",
        "FEATURE" | "FITUR" => "FEATURE",
        "OTHER" | "LAINNYA" | "LAIN" => "OTHER",
        _ => {
            return Err(ComplaintError::Validation(format!(
                "Validasi gagal: kategori harus salah satu dari {:?}",
                dto_complaint::COMPLAINT_CATEGORIES
            )));
        }
    };
    Ok(canonical.to_string())
}

fn normalize_priority(raw: &str) -> Result<String, ComplaintError> {
    let value = raw.trim().to_ascii_uppercase().replace([' ', '-'], "_");
    let canonical = match value.as_str() {
        "LOW" | "RENDAH" => "LOW",
        "MEDIUM" | "SEDANG" | "NORMAL" => "MEDIUM",
        "HIGH" | "TINGGI" | "URGENT" | "MENDESAK" => "HIGH",
        _ => {
            return Err(ComplaintError::Validation(format!(
                "Validasi gagal: prioritas harus salah satu dari {:?}",
                dto_complaint::COMPLAINT_PRIORITIES
            )));
        }
    };
    Ok(canonical.to_string())
}

/// Nomor tiket unik yang mudah dibaca, mis. `TKT-20261203-AB12CD`.
fn generate_ticket_number() -> String {
    let now = Utc::now();
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    format!(
        "TKT-{}-{}",
        now.format("%Y%m%d"),
        suffix[..6].to_uppercase()
    )
}

/// Normalisasi filter query agar cocok dengan nilai yang tersimpan.
fn normalize_params(
    params: &dto_complaint::QueryParams,
) -> Result<dto_complaint::QueryParams, ComplaintError> {
    let mut normalized = params.clone();

    normalized.status = match params
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(normalize_status(value)?),
        None => None,
    };

    normalized.category = match params
        .category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(normalize_category(value)?),
        None => None,
    };

    normalized.priority = match params
        .priority
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(normalize_priority(value)?),
        None => None,
    };

    Ok(normalized)
}

pub struct ComplaintService;

impl ComplaintService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_complaint::CreateComplaintDto,
    ) -> Result<dto_complaint::ComplaintItem, ComplaintError> {
        payload.validate()?;

        // Pastikan toko yang dipilih memang dalam lingkup user.
        if let Some(store_id) = payload.store_id {
            ensure_store_allowed(db, auth, store_id).await?;
        }

        let category = normalize_category(&payload.category)?;
        let priority = match payload
            .priority
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(value) => normalize_priority(value)?,
            None => "MEDIUM".to_string(),
        };

        let created = ComplaintRepository::create(
            db,
            NewComplaint {
                ticket_number: generate_ticket_number(),
                user_id: auth.id,
                store_id: payload.store_id,
                subject: payload.subject.trim().to_string(),
                category,
                priority,
                description: payload.description.trim().to_string(),
            },
        )
        .await
        .map_err(internal("create complaint"))?;

        // Notifikasi untuk seluruh SUPER_ADMIN (best-effort).
        NotificationService::notify_super_admins(
            db,
            "COMPLAINT",
            "Pengaduan baru",
            format!("{} mengirim pengaduan: {}", auth.email, created.subject),
            Some("/complaints"),
        )
        .await;

        Ok(created)
    }

    // ==================== LIST ====================

    /// Tiket milik user sendiri (OWNER / MANAGER / CASHIER).
    pub async fn list_mine(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_complaint::QueryParams,
    ) -> Result<(Vec<dto_complaint::ComplaintItem>, PaginationMeta), ComplaintError> {
        let normalized = normalize_params(params)?;
        ComplaintRepository::list(db, &normalized, Some(auth.id))
            .await
            .map_err(internal("list complaint tickets"))
    }

    /// Seluruh tiket lintas tenant (SUPER_ADMIN).
    pub async fn list_all(
        db: &DatabaseConnection,
        params: &dto_complaint::QueryParams,
    ) -> Result<(Vec<dto_complaint::ComplaintItem>, PaginationMeta), ComplaintError> {
        let normalized = normalize_params(params)?;
        ComplaintRepository::list(db, &normalized, None)
            .await
            .map_err(internal("list all complaint tickets"))
    }

    // ==================== UPDATE (SUPER_ADMIN) ====================

    pub async fn update_status(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_complaint::UpdateComplaintDto,
    ) -> Result<dto_complaint::ComplaintItem, ComplaintError> {
        payload.validate()?;

        let status = normalize_status(&payload.status)?;
        let priority = match payload
            .priority
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(value) => Some(normalize_priority(value)?),
            None => None,
        };
        let admin_response = payload
            .admin_response
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);

        let updated =
            ComplaintRepository::update_handling(db, id, status, admin_response, priority, auth.id)
                .await
                .map_err(|e| {
                    if e == COMPLAINT_NOT_FOUND {
                        ComplaintError::NotFound("Tiket pengaduan tidak ditemukan".to_string())
                    } else {
                        internal("update complaint")(e)
                    }
                })?;

        // Beri tahu pelapor (role toko) bahwa tiketnya sudah ditindaklanjuti.
        if updated.user_id != auth.id {
            let status_label = match updated.status.as_str() {
                "IN_PROGRESS" => "sedang diproses",
                "RESOLVED" => "selesai",
                "CLOSED" => "ditutup",
                _ => "baru",
            };
            let response_note = updated
                .admin_response
                .as_deref()
                .map(|response| format!(" Tanggapan: {}", response))
                .unwrap_or_default();

            NotificationService::notify_user(
                db,
                updated.user_id,
                "COMPLAINT",
                "Pengaduan ditindaklanjuti",
                format!(
                    "Tiket {} berstatus {}.{}",
                    updated.ticket_number, status_label, response_note
                ),
                Some("/complaints"),
            )
            .await;
        }

        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_status_aliases() {
        assert_eq!(normalize_status("open").unwrap(), "OPEN");
        assert_eq!(normalize_status(" diproses ").unwrap(), "IN_PROGRESS");
        assert_eq!(normalize_status("selesai").unwrap(), "RESOLVED");
        assert_eq!(normalize_status("TUTUP").unwrap(), "CLOSED");
        assert!(normalize_status("unknown").is_err());
    }

    #[test]
    fn normalizes_category_and_priority() {
        assert_eq!(normalize_category("teknis").unwrap(), "TECHNICAL");
        assert_eq!(normalize_category("Pembayaran").unwrap(), "BILLING");
        assert_eq!(normalize_priority("tinggi").unwrap(), "HIGH");
        assert_eq!(normalize_priority("normal").unwrap(), "MEDIUM");
        assert!(normalize_priority("").is_err());
    }

    #[test]
    fn ticket_number_is_unique_and_prefixed() {
        let first = generate_ticket_number();
        let second = generate_ticket_number();

        assert!(first.starts_with("TKT-"));
        assert_eq!(first.len(), 4 + 8 + 1 + 6);
        assert_ne!(first, second);
    }
}
