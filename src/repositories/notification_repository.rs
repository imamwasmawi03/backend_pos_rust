use chrono::Utc;
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder,
};

use entity::{notifications, users};

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_notification::{NotificationItem, NotificationQueryParams};

pub struct NotificationRepository;

impl NotificationRepository {
    // ==================== CREATE ====================

    /// Buat satu notifikasi untuk user tertentu.
    pub async fn create_for_user(
        db: &DatabaseConnection,
        user_id: i32,
        kind: &str,
        title: &str,
        message: &str,
        link: Option<&str>,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();

        notifications::ActiveModel {
            id: ActiveValue::NotSet,
            user_id: ActiveValue::Set(user_id),
            kind: ActiveValue::Set(kind.to_string()),
            title: ActiveValue::Set(title.to_string()),
            message: ActiveValue::Set(message.to_string()),
            link: ActiveValue::Set(link.map(ToString::to_string)),
            is_read: ActiveValue::Set(false),
            read_at: ActiveValue::Set(None),
            created_at: ActiveValue::Set(now),
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Buat notifikasi untuk seluruh akun SUPER_ADMIN.
    ///
    /// Best-effort: dipanggil setelah operasi utama berhasil. Bila gagal,
    /// pemanggil hanya mencatat warning (tidak membatalkan operasi utama).
    pub async fn create_for_super_admins(
        db: &DatabaseConnection,
        kind: &str,
        title: &str,
        message: &str,
        link: Option<&str>,
    ) -> Result<usize, String> {
        let admins = users::Entity::find()
            .filter(users::Column::Role.eq("SUPER_ADMIN"))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let mut created = 0usize;

        for admin in admins {
            Self::create_for_user(db, admin.id, kind, title, message, link).await?;
            created += 1;
        }

        Ok(created)
    }

    /// Daftar user aktif (opsional difilter per role) untuk broadcast.
    pub async fn active_user_ids(
        db: &DatabaseConnection,
        role: Option<&str>,
    ) -> Result<Vec<i32>, String> {
        let mut query =
            users::Entity::find().filter(users::Column::Status.is_in(["ACTIVE", "active"]));

        if let Some(role) = role {
            query = query.filter(users::Column::Role.eq(role));
        }

        let models = query.all(db).await.map_err(|e| e.to_string())?;
        Ok(models.into_iter().map(|user| user.id).collect())
    }

    /// Buat notifikasi broadcast untuk sekumpulan user.
    pub async fn create_broadcast(
        db: &DatabaseConnection,
        user_ids: &[i32],
        kind: &str,
        title: &str,
        message: &str,
        link: Option<&str>,
    ) -> Result<usize, String> {
        let now = Utc::now().fixed_offset();
        let mut created = 0usize;

        for user_id in user_ids {
            notifications::ActiveModel {
                id: ActiveValue::NotSet,
                user_id: ActiveValue::Set(*user_id),
                kind: ActiveValue::Set(kind.to_string()),
                title: ActiveValue::Set(title.to_string()),
                message: ActiveValue::Set(message.to_string()),
                link: ActiveValue::Set(link.map(ToString::to_string)),
                is_read: ActiveValue::Set(false),
                read_at: ActiveValue::Set(None),
                created_at: ActiveValue::Set(now),
            }
            .insert(db)
            .await
            .map_err(|e| e.to_string())?;

            created += 1;
        }

        Ok(created)
    }

    // ==================== READ ====================

    pub async fn list(
        db: &DatabaseConnection,
        user_id: i32,
        params: &NotificationQueryParams,
    ) -> Result<(Vec<NotificationItem>, PaginationMeta), String> {
        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        let mut query = notifications::Entity::find()
            .filter(notifications::Column::UserId.eq(user_id))
            .order_by_desc(notifications::Column::CreatedAt)
            .order_by_desc(notifications::Column::Id);

        if params.unread_only {
            query = query.filter(notifications::Column::IsRead.eq(false));
        }

        let paginator = query.paginate(db, page_size);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let models = paginator
            .fetch_page(current_page.saturating_sub(1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        Ok((
            models.into_iter().map(to_item).collect(),
            PaginationMeta {
                current_page,
                page_size: page_size as usize,
                total_items,
                total_pages: total_items.div_ceil(page_size as usize),
            },
        ))
    }

    pub async fn unread_count(db: &DatabaseConnection, user_id: i32) -> Result<i64, String> {
        let total = notifications::Entity::find()
            .filter(notifications::Column::UserId.eq(user_id))
            .filter(notifications::Column::IsRead.eq(false))
            .count(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(total as i64)
    }

    // ==================== UPDATE ====================

    /// Tandai satu notifikasi sebagai dibaca. `None` bila tidak ditemukan
    /// atau bukan milik user.
    pub async fn mark_read(
        db: &DatabaseConnection,
        user_id: i32,
        id: i32,
    ) -> Result<Option<NotificationItem>, String> {
        let model = notifications::Entity::find_by_id(id)
            .filter(notifications::Column::UserId.eq(user_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let Some(model) = model else {
            return Ok(None);
        };

        if model.is_read {
            return Ok(Some(to_item(model)));
        }

        let now = Utc::now().fixed_offset();
        let mut active: notifications::ActiveModel = model.into();
        active.is_read = ActiveValue::Set(true);
        active.read_at = ActiveValue::Set(Some(now));

        let updated = active.update(db).await.map_err(|e| e.to_string())?;
        Ok(Some(to_item(updated)))
    }

    /// Tandai semua notifikasi milik user sebagai dibaca.
    /// Mengembalikan jumlah baris yang berubah.
    pub async fn mark_all_read(db: &DatabaseConnection, user_id: i32) -> Result<u64, String> {
        let now = Utc::now().fixed_offset();

        let result = notifications::Entity::update_many()
            .col_expr(notifications::Column::IsRead, Expr::value(true))
            .col_expr(notifications::Column::ReadAt, Expr::value(now))
            .filter(notifications::Column::UserId.eq(user_id))
            .filter(notifications::Column::IsRead.eq(false))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(result.rows_affected)
    }
}

fn to_item(model: notifications::Model) -> NotificationItem {
    NotificationItem {
        id: model.id,
        kind: model.kind,
        title: model.title,
        message: model.message,
        link: model.link,
        is_read: model.is_read,
        read_at: model.read_at.map(|date| date.to_rfc3339()),
        created_at: model.created_at.to_rfc3339(),
    }
}
