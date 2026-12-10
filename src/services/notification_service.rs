use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_notification::{
    BroadcastNotificationDto, NotificationItem, NotificationQueryParams, BROADCAST_AUDIENCES,
};
use crate::repositories::notification_repository::NotificationRepository;

crate::feature_error! {
    pub enum NotificationError {
        Validation,
        NotFound,
        Internal,
    }
}

fn internal(context: &'static str) -> impl FnOnce(String) -> NotificationError {
    move |e| {
        tracing::error!("{} failed: {}", context, e);
        NotificationError::Internal("Terjadi kesalahan pada server".to_string())
    }
}

pub struct NotificationService;

/// Normalisasi pilihan penerima broadcast. `None` / kosong berarti `ALL`.
fn normalize_audience(raw: Option<&str>) -> Result<&'static str, NotificationError> {
    let value = raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("ALL")
        .to_ascii_uppercase();

    BROADCAST_AUDIENCES
        .iter()
        .copied()
        .find(|audience| *audience == value.as_str())
        .ok_or_else(|| {
            NotificationError::Validation(format!(
                "Validasi gagal: penerima harus salah satu dari {:?}",
                BROADCAST_AUDIENCES
            ))
        })
}

/// Link notifikasi hanya boleh path internal (`/...`) agar tidak menjadi
/// vektor redirect ke domain lain atau skema berbahaya.
fn normalize_link(raw: Option<&str>) -> Result<Option<String>, NotificationError> {
    let Some(link) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    if link.len() > 300 {
        return Err(NotificationError::Validation(
            "Validasi gagal: link maksimal 300 karakter".to_string(),
        ));
    }

    if !link.starts_with('/') || link.starts_with("//") {
        return Err(NotificationError::Validation(
            "Validasi gagal: link harus berupa path internal yang diawali '/'".to_string(),
        ));
    }

    Ok(Some(link.to_string()))
}

impl NotificationService {
    // ==================== EVENT HOOK ====================

    /// Kirim notifikasi ke satu user tertentu (best-effort).
    pub async fn notify_user(
        db: &DatabaseConnection,
        user_id: i32,
        kind: &str,
        title: &str,
        message: impl Into<String>,
        link: Option<&str>,
    ) {
        let message = message.into();

        if let Err(e) =
            NotificationRepository::create_for_user(db, user_id, kind, title, &message, link).await
        {
            tracing::warn!("Create user notification failed: {}", e);
        }
    }

    /// Kirim notifikasi ke seluruh SUPER_ADMIN.
    ///
    /// Sengaja tidak mengembalikan error ke pemanggil: kegagalan notifikasi
    /// tidak boleh membatalkan operasi utama (registrasi, pengaduan, dll).
    pub async fn notify_super_admins(
        db: &DatabaseConnection,
        kind: &str,
        title: &str,
        message: impl Into<String>,
        link: Option<&str>,
    ) {
        let message = message.into();

        if let Err(e) =
            NotificationRepository::create_for_super_admins(db, kind, title, &message, link).await
        {
            tracing::warn!("Create super admin notification failed: {}", e);
        }
    }

    // ==================== BROADCAST (SUPER_ADMIN) ====================

    /// Kirim notifikasi broadcast ke seluruh user aktif, atau ke role tertentu.
    pub async fn broadcast(
        db: &DatabaseConnection,
        payload: &BroadcastNotificationDto,
    ) -> Result<usize, NotificationError> {
        payload.validate()?;

        let title = payload.title.trim();
        let message = payload.message.trim();

        if title.len() < 3 {
            return Err(NotificationError::Validation(
                "Validasi gagal: judul notifikasi minimal 3 karakter".to_string(),
            ));
        }
        if message.len() < 3 {
            return Err(NotificationError::Validation(
                "Validasi gagal: pesan notifikasi minimal 3 karakter".to_string(),
            ));
        }

        let audience = normalize_audience(payload.audience.as_deref())?;
        let role_filter = (audience != "ALL").then_some(audience);
        let link = normalize_link(payload.link.as_deref())?;

        let user_ids = NotificationRepository::active_user_ids(db, role_filter)
            .await
            .map_err(internal("find broadcast recipients"))?;

        if user_ids.is_empty() {
            return Ok(0);
        }

        NotificationRepository::create_broadcast(
            db,
            &user_ids,
            "BROADCAST",
            title,
            message,
            link.as_deref(),
        )
        .await
        .map_err(internal("create broadcast notifications"))
    }

    // ==================== READ ====================

    pub async fn list(
        db: &DatabaseConnection,
        user_id: i32,
        params: &NotificationQueryParams,
    ) -> Result<(Vec<NotificationItem>, PaginationMeta), NotificationError> {
        NotificationRepository::list(db, user_id, params)
            .await
            .map_err(internal("list notifications"))
    }

    pub async fn unread_count(
        db: &DatabaseConnection,
        user_id: i32,
    ) -> Result<i64, NotificationError> {
        NotificationRepository::unread_count(db, user_id)
            .await
            .map_err(internal("count unread notifications"))
    }

    // ==================== UPDATE ====================

    pub async fn mark_read(
        db: &DatabaseConnection,
        user_id: i32,
        id: i32,
    ) -> Result<NotificationItem, NotificationError> {
        NotificationRepository::mark_read(db, user_id, id)
            .await
            .map_err(internal("mark notification read"))?
            .ok_or_else(|| NotificationError::NotFound("Notifikasi tidak ditemukan".to_string()))
    }

    pub async fn mark_all_read(
        db: &DatabaseConnection,
        user_id: i32,
    ) -> Result<u64, NotificationError> {
        NotificationRepository::mark_all_read(db, user_id)
            .await
            .map_err(internal("mark all notifications read"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_broadcast_audience() {
        assert_eq!(normalize_audience(None).unwrap(), "ALL");
        assert_eq!(normalize_audience(Some(" owner ")).unwrap(), "OWNER");
        assert_eq!(
            normalize_audience(Some("SUPER_ADMIN")).unwrap(),
            "SUPER_ADMIN"
        );
        assert!(normalize_audience(Some("CUSTOMER")).is_err());
    }

    #[test]
    fn broadcast_link_must_be_internal_path() {
        assert_eq!(
            normalize_link(Some(" /dashboard ")).unwrap(),
            Some("/dashboard".to_string())
        );
        assert_eq!(normalize_link(Some("  ")).unwrap(), None);
        assert!(normalize_link(Some("https://example.com")).is_err());
        assert!(normalize_link(Some("//example.com")).is_err());
    }
}
