//! Repository point loyalty: buku besar point, pengaturan owner, dan member.
//!
//! Semua perubahan saldo point **wajib** melewati [`LoyaltyRepository::record`]
//! agar saldo (`customers.points`) dan histori (`loyalty_points`) selalu
//! konsisten dan tercatat dalam transaksi database yang sama.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use entity::{
    audit_logs, customers, loyalty_points, membership_tiers, owner_loyalty_settings, stores, users,
};
use rust_decimal::Decimal;
use sea_orm::{
    prelude::DateTimeWithTimeZone, ActiveModelTrait, ActiveValue, ColumnTrait, Condition,
    ConnectionTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect,
};

use crate::dtos::dto_loyalty::{self, POINT_TYPE_ADJUSTMENT, POINT_TYPE_EARN, POINT_TYPE_REVERSAL};

/// Default pengaturan bila owner belum pernah menyimpan pengaturan loyalty.
pub const DEFAULT_EARN_RATE: i64 = 10_000;
pub const DEFAULT_REDEEM_VALUE: i64 = 100;
pub const DEFAULT_MIN_REDEEM: i64 = 10;

/// Modul audit untuk loyalty.
pub const AUDIT_MODULE: &str = "LOYALTY";

/// Arah perubahan saldo point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerDirection {
    /// Saldo bertambah (EARN, ADJUSTMENT positif, redeem yang dikembalikan).
    Credit,
    /// Saldo berkurang (REDEEM, REVERSAL earn, ADJUSTMENT negatif).
    Debit,
}

/// Satu peristiwa point yang akan dicatat.
pub struct LedgerEntry<'a> {
    pub owner_id: i32,
    pub customer_id: i32,
    pub store_id: Option<i32>,
    pub transaction_type: &'a str,
    pub direction: LedgerDirection,
    /// Unit point (selalu positif).
    pub points: Decimal,
    pub reference_type: Option<&'a str>,
    pub reference_id: Option<i32>,
    pub order_id: Option<i32>,
    pub order_number: Option<&'a str>,
    pub description: Option<String>,
    pub created_by: Option<i32>,
    pub expires_at: Option<DateTimeWithTimeZone>,
}

/// Hasil pencatatan satu peristiwa point.
#[derive(Debug, Clone)]
pub struct LedgerOutcome {
    pub balance_before: Decimal,
    pub balance_after: Decimal,
    /// Bagian yang tidak bisa dibukukan karena saldo tidak cukup
    /// (hanya pada operasi debit).
    pub shortfall: Decimal,
}

pub struct LoyaltyRepository;

impl LoyaltyRepository {
    // ==================== PENGATURAN OWNER ====================

    /// Pengaturan loyalty owner; membuat baris default bila belum ada.
    pub async fn ensure_settings<C: ConnectionTrait>(
        db: &C,
        owner_id: i32,
    ) -> Result<owner_loyalty_settings::Model, String> {
        if let Some(existing) = owner_loyalty_settings::Entity::find()
            .filter(owner_loyalty_settings::Column::OwnerId.eq(owner_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(existing);
        }

        let now = Utc::now().fixed_offset();
        owner_loyalty_settings::ActiveModel {
            owner_id: ActiveValue::Set(owner_id),
            loyalty_enabled: ActiveValue::Set(true),
            earn_rate: ActiveValue::Set(Decimal::from(DEFAULT_EARN_RATE)),
            redeem_value: ActiveValue::Set(Decimal::from(DEFAULT_REDEEM_VALUE)),
            min_redeem: ActiveValue::Set(Decimal::from(DEFAULT_MIN_REDEEM)),
            expiry_days: ActiveValue::Set(None),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn update_settings<C: ConnectionTrait>(
        db: &C,
        owner_id: i32,
        payload: &dto_loyalty::UpdateLoyaltySettingsDto,
    ) -> Result<owner_loyalty_settings::Model, String> {
        let existing = Self::ensure_settings(db, owner_id).await?;
        let mut active: owner_loyalty_settings::ActiveModel = existing.into();

        active.loyalty_enabled = ActiveValue::Set(payload.loyalty_enabled);
        active.earn_rate = ActiveValue::Set(payload.earn_rate);
        active.redeem_value = ActiveValue::Set(payload.redeem_value);
        active.min_redeem = ActiveValue::Set(payload.min_redeem);
        // 0 diperlakukan sama dengan tanpa kedaluwarsa.
        active.expiry_days = ActiveValue::Set(payload.expiry_days.filter(|days| *days > 0));
        active.updated_at = ActiveValue::Set(Utc::now().fixed_offset());

        active.update(db).await.map_err(|e| e.to_string())
    }

    // ==================== LEDGER ====================

    /// Catat satu peristiwa point dan perbarui saldo member.
    ///
    /// - Operasi debit tidak pernah membuat saldo negatif: bila saldo tidak
    ///   cukup, yang dibukukan hanya sebesar saldo dan sisanya dilaporkan
    ///   sebagai `shortfall` agar pemanggil bisa menandai selisihnya.
    /// - Anti-duplikasi EARN/REDEEM per order dijamin unique index database.
    pub async fn record<C: ConnectionTrait>(
        db: &C,
        entry: LedgerEntry<'_>,
    ) -> Result<LedgerOutcome, String> {
        if entry.points < Decimal::ZERO {
            return Err("Points must not be negative".to_string());
        }

        // Kunci baris pelanggan agar saldo tidak diubah dua transaksi paralel.
        let customer = customers::Entity::find_by_id(entry.customer_id)
            .lock_exclusive()
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Member not found".to_string())?;

        if customer.owner_id != Some(entry.owner_id) {
            return Err("Member belongs to another owner".to_string());
        }

        let current = customer.points.unwrap_or(Decimal::ZERO);
        let points = entry.points.round_dp(0);

        let (booked, before, after, shortfall) = match entry.direction {
            LedgerDirection::Credit => (points, current, current + points, Decimal::ZERO),
            LedgerDirection::Debit => {
                let available = std::cmp::max(current, Decimal::ZERO);
                let booked = points.min(available);
                (
                    booked,
                    current,
                    current - booked,
                    (points - booked).max(Decimal::ZERO),
                )
            }
        };

        let now = Utc::now().fixed_offset();

        let mut active: customers::ActiveModel = customer.into();
        active.points = ActiveValue::Set(Some(after));
        active.updated_at = ActiveValue::Set(Some(now));
        active.update(db).await.map_err(|e| e.to_string())?;

        loyalty_points::ActiveModel {
            owner_id: ActiveValue::Set(entry.owner_id),
            customer_id: ActiveValue::Set(entry.customer_id),
            store_id: ActiveValue::Set(entry.store_id),
            transaction_type: ActiveValue::Set(entry.transaction_type.to_string()),
            points: ActiveValue::Set(booked),
            reference_type: ActiveValue::Set(entry.reference_type.map(str::to_string)),
            reference_id: ActiveValue::Set(entry.reference_id),
            order_id: ActiveValue::Set(entry.order_id),
            order_number: ActiveValue::Set(entry.order_number.map(str::to_string)),
            balance_before: ActiveValue::Set(before),
            balance_after: ActiveValue::Set(after),
            description: ActiveValue::Set(entry.description),
            created_by: ActiveValue::Set(entry.created_by),
            expires_at: ActiveValue::Set(entry.expires_at),
            created_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(LedgerOutcome {
            balance_before: before,
            balance_after: after,
            shortfall,
        })
    }

    /// Waktu kedaluwarsa untuk point baru menurut pengaturan owner.
    pub fn expiry_for(
        settings: &owner_loyalty_settings::Model,
        now: DateTimeWithTimeZone,
    ) -> Option<DateTimeWithTimeZone> {
        settings
            .expiry_days
            .filter(|days| *days > 0)
            .map(|days| now + chrono::Duration::days(i64::from(days)))
    }

    /// Point EARN yang sudah dibatalkan untuk sebuah order (dikembalikan ke
    /// member sebagai pemakaian redeem baru bila melebihi point yang didapat).
    pub async fn reversed_earn_for_order<C: ConnectionTrait>(
        db: &C,
        order_id: i32,
    ) -> Result<Decimal, String> {
        let rows = loyalty_points::Entity::find()
            .select_only()
            .column(loyalty_points::Column::Points)
            .filter(loyalty_points::Column::OrderId.eq(order_id))
            .filter(loyalty_points::Column::TransactionType.eq(POINT_TYPE_REVERSAL))
            .filter(loyalty_points::Column::ReferenceType.eq("RETURN"))
            .into_tuple::<Decimal>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(rows.iter().copied().sum())
    }

    /// Point redeem yang sudah dikembalikan untuk sebuah order. Dicatat sebagai
    /// ADJUSTMENT (+ dengan `reference_type = RETURN`) agar tidak tercampur
    /// dengan pembatalan EARN.
    ///
    /// `legacy_reference_id` opsional: sebelum data retur lama ikut menyimpan
    /// `order_id` di ledger, baris pengembalian redeem hanya dikenali lewat
    /// `reference_id` (id retur) tanpa `order_id`. Baris seperti itu ikut
    /// dihitung agar pengembalian redeem tidak terlewat pada retur lanjutan.
    pub async fn redeem_refunded_for_order<C: ConnectionTrait>(
        db: &C,
        order_id: i32,
        legacy_reference_id: Option<i32>,
    ) -> Result<Decimal, String> {
        let mut query = loyalty_points::Entity::find()
            .select_only()
            .column(loyalty_points::Column::Points)
            .filter(loyalty_points::Column::TransactionType.eq(POINT_TYPE_ADJUSTMENT))
            .filter(loyalty_points::Column::ReferenceType.eq("RETURN"));

        query = match legacy_reference_id {
            Some(return_id) => query.filter(
                Condition::any()
                    .add(loyalty_points::Column::OrderId.eq(order_id))
                    .add(
                        Condition::all()
                            .add(loyalty_points::Column::ReferenceId.eq(return_id))
                            .add(loyalty_points::Column::OrderId.is_null()),
                    ),
            ),
            None => query.filter(loyalty_points::Column::OrderId.eq(order_id)),
        };

        let rows = query
            .into_tuple::<Decimal>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(rows.iter().copied().sum())
    }

    // ==================== MEMBER ====================

    pub async fn get_customer<C: ConnectionTrait>(
        db: &C,
        id: i32,
    ) -> Result<Option<customers::Model>, String> {
        customers::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Nomor keanggotaan unik per owner, dibuat berurutan.
    pub async fn next_membership_number<C: ConnectionTrait>(
        db: &C,
        owner_id: i32,
    ) -> Result<String, String> {
        let last_id = customers::Entity::find()
            .filter(customers::Column::OwnerId.eq(owner_id))
            .order_by_desc(customers::Column::Id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .map(|c| c.id)
            .unwrap_or(0);

        let mut seq = u64::try_from(std::cmp::max(i64::from(last_id), 0)).unwrap_or(0) + 1;
        loop {
            let candidate = format!("MBR-{seq:06}");
            if !Self::membership_number_exists(db, owner_id, &candidate, None).await? {
                return Ok(candidate);
            }
            seq += 1;
        }
    }

    pub async fn membership_number_exists<C: ConnectionTrait>(
        db: &C,
        owner_id: i32,
        number: &str,
        exclude_id: Option<i32>,
    ) -> Result<bool, String> {
        let mut query = customers::Entity::find()
            .filter(customers::Column::OwnerId.eq(owner_id))
            .filter(customers::Column::MembershipNumber.eq(number.to_string()));

        if let Some(id) = exclude_id {
            query = query.filter(customers::Column::Id.ne(id));
        }

        Ok(query.count(db).await.map_err(|e| e.to_string())? > 0)
    }

    /// Daftar member dalam lingkup owner.
    pub async fn list_members(
        db: &DatabaseConnection,
        params: &dto_loyalty::MemberQueryParams,
        allowed_owner_ids: Option<&[i32]>,
        owner_filter: Option<i32>,
    ) -> Result<(Vec<dto_loyalty::Member>, usize, usize), String> {
        let mut query = customers::Entity::find().filter(customers::Column::IsMember.eq(true));

        if let Some(ids) = allowed_owner_ids {
            if ids.is_empty() {
                return Ok((Vec::new(), 0, 0));
            }
            query = query.filter(customers::Column::OwnerId.is_in(ids.to_vec()));
        } else if let Some(owner_id) = owner_filter {
            query = query.filter(customers::Column::OwnerId.eq(owner_id));
        }

        if !params.search.trim().is_empty() {
            let term = params.search.trim();
            query = query.filter(
                Condition::any()
                    .add(customers::Column::MembershipNumber.contains(term))
                    .add(customers::Column::Name.contains(term))
                    .add(customers::Column::Phone.contains(term))
                    .add(customers::Column::Email.contains(term)),
            );
        }

        if let Some(raw) = params.is_active.as_deref() {
            if !raw.is_empty() {
                query = query.filter(customers::Column::IsActive.eq(raw.to_string()));
            }
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "membership_number" => query.order_by(customers::Column::MembershipNumber, direction),
            "name" => query.order_by(customers::Column::Name, direction),
            "points" => query.order_by(customers::Column::Points, direction),
            "member_since" => query.order_by(customers::Column::MemberSince, direction),
            "is_active" => query.order_by(customers::Column::IsActive, direction),
            "store_id" => query.order_by(customers::Column::StoreId, direction),
            "created_at" => query.order_by(customers::Column::CreatedAt, direction),
            _ => query.order_by_asc(customers::Column::Id),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let rows = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let member_dtos = Self::to_member_dtos(db, rows).await?;
        Ok((member_dtos, total_items, total_pages))
    }

    pub async fn member_summary(
        db: &DatabaseConnection,
        allowed_owner_ids: Option<&[i32]>,
        owner_filter: Option<i32>,
    ) -> Result<dto_loyalty::MemberSummary, String> {
        let mut base = customers::Entity::find().filter(customers::Column::IsMember.eq(true));

        if let Some(ids) = allowed_owner_ids {
            if ids.is_empty() {
                return Ok(dto_loyalty::MemberSummary {
                    total_members: 0,
                    active_members: 0,
                    total_points: Decimal::ZERO,
                });
            }
            base = base.filter(customers::Column::OwnerId.is_in(ids.to_vec()));
        } else if let Some(owner_id) = owner_filter {
            base = base.filter(customers::Column::OwnerId.eq(owner_id));
        }

        let total_members = base.clone().count(db).await.map_err(|e| e.to_string())? as usize;
        let active_members = base
            .clone()
            .filter(customers::Column::IsActive.eq("true"))
            .count(db)
            .await
            .map_err(|e| e.to_string())? as usize;

        let points = base
            .select_only()
            .column_as(customers::Column::Points.sum(), "total")
            .into_tuple::<Option<Decimal>>()
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .flatten();

        Ok(dto_loyalty::MemberSummary {
            total_members,
            active_members,
            total_points: points.unwrap_or(Decimal::ZERO),
        })
    }

    pub async fn to_member_dtos(
        db: &DatabaseConnection,
        models: Vec<customers::Model>,
    ) -> Result<Vec<dto_loyalty::Member>, String> {
        if models.is_empty() {
            return Ok(Vec::new());
        }

        let store_ids: Vec<i32> = models
            .iter()
            .map(|m| m.store_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let tier_ids: Vec<i32> = models
            .iter()
            .filter_map(|m| m.membership_tier_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let store_names: HashMap<i32, String> = stores::Entity::find()
            .filter(stores::Column::Id.is_in(store_ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|s| (s.id, s.name_store))
            .collect();

        let tier_names: HashMap<i32, String> = if tier_ids.is_empty() {
            HashMap::new()
        } else {
            membership_tiers::Entity::find()
                .filter(membership_tiers::Column::Id.is_in(tier_ids))
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|t| (t.id, t.name))
                .collect()
        };

        Ok(models
            .into_iter()
            .map(|m| dto_loyalty::Member {
                id: m.id,
                owner_id: m.owner_id,
                store_id: m.store_id,
                store_name: store_names
                    .get(&m.store_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Store #{}", m.store_id)),
                customer_code: m.customer_code,
                membership_number: m.membership_number,
                name: m.name,
                phone: m.phone,
                email: m.email,
                address: m.address,
                gender: m.gender,
                is_active: m.is_active.eq_ignore_ascii_case("true"),
                is_member: m.is_member,
                membership_tier_id: m.membership_tier_id,
                membership_tier_name: m
                    .membership_tier_id
                    .and_then(|id| tier_names.get(&id).cloned()),
                points: m.points.unwrap_or(Decimal::ZERO),
                member_since: m.member_since.map(|v| v.to_rfc3339()),
                member_notes: m.member_notes,
                created_at: m.created_at.map(|v| v.to_rfc3339()),
                updated_at: m.updated_at.map(|v| v.to_rfc3339()),
            })
            .collect())
    }

    // ==================== RIWAYAT POINT ====================

    pub async fn list_point_history(
        db: &DatabaseConnection,
        params: &dto_loyalty::PointHistoryQueryParams,
        allowed_owner_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_loyalty::PointHistoryItem>, usize, usize), String> {
        let mut query = loyalty_points::Entity::find();

        if let Some(ids) = allowed_owner_ids {
            if ids.is_empty() {
                return Ok((Vec::new(), 0, 0));
            }
            query = query.filter(loyalty_points::Column::OwnerId.is_in(ids.to_vec()));
        }

        if let Some(customer_id) = params.customer_id {
            query = query.filter(loyalty_points::Column::CustomerId.eq(customer_id));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(loyalty_points::Column::StoreId.eq(store_id));
        }

        if let Some(kind) = params.transaction_type.as_deref() {
            if !kind.is_empty() {
                query =
                    query.filter(loyalty_points::Column::TransactionType.eq(kind.to_uppercase()));
            }
        }

        // Batas tanggal dihitung pada zona waktu lokal server (WIB) agar sesuai
        // dengan tanggal yang dilihat pengguna pada struk & halaman.
        if let Some(start) = params.start_date {
            query = query.filter(loyalty_points::Column::CreatedAt.gte(start_of_day(start)));
        }

        if let Some(end) = params.end_date {
            query = query.filter(loyalty_points::Column::CreatedAt.lt(start_of_next_day(end)));
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("asc") {
            sea_orm::Order::Asc
        } else {
            sea_orm::Order::Desc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "points" => query.order_by(loyalty_points::Column::Points, direction),
            "transaction_type" => {
                query.order_by(loyalty_points::Column::TransactionType, direction)
            }
            "created_at" => query.order_by(loyalty_points::Column::CreatedAt, direction),
            _ => query.order_by(loyalty_points::Column::Id, direction),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let rows = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let store_ids: Vec<i32> = rows
            .iter()
            .filter_map(|r| r.store_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let user_ids: Vec<i32> = rows
            .iter()
            .filter_map(|r| r.created_by)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let store_names: HashMap<i32, String> = stores::Entity::find()
            .filter(stores::Column::Id.is_in(store_ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|s| (s.id, s.name_store))
            .collect();

        let user_names = Self::user_names(db, user_ids).await?;

        let items = rows
            .into_iter()
            .map(|row| dto_loyalty::PointHistoryItem {
                id: row.id,
                customer_id: row.customer_id,
                store_id: row.store_id,
                store_name: row.store_id.and_then(|id| store_names.get(&id).cloned()),
                direction: ledger_direction(&row.transaction_type),
                transaction_type: row.transaction_type,
                points: row.points,
                reference_type: row.reference_type,
                reference_id: row.reference_id,
                order_id: row.order_id,
                order_number: row.order_number,
                description: row.description,
                created_by: row.created_by,
                created_by_name: row.created_by.and_then(|id| user_names.get(&id).cloned()),
                balance_after: row.balance_after,
                expires_at: row.expires_at.map(|v| v.to_rfc3339()),
                created_at: row.created_at.to_rfc3339(),
            })
            .collect();

        Ok((items, total_items, total_pages))
    }

    // ==================== AUDIT ====================

    pub async fn insert_audit<C: ConnectionTrait>(
        db: &C,
        entry: AuditLogEntry<'_>,
    ) -> Result<(), String> {
        audit_logs::ActiveModel {
            module: ActiveValue::Set(entry.module.to_string()),
            action: ActiveValue::Set(entry.action.to_string()),
            entity_type: ActiveValue::Set(entry.entity_type.to_string()),
            entity_id: ActiveValue::Set(entry.entity_id),
            store_id: ActiveValue::Set(entry.store_id),
            user_id: ActiveValue::Set(entry.user_id),
            description: ActiveValue::Set(entry.description),
            metadata: ActiveValue::Set(entry.metadata),
            created_at: ActiveValue::Set(Utc::now().fixed_offset()),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    pub async fn list_audit(
        db: &DatabaseConnection,
        params: &dto_loyalty::PointHistoryQueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_loyalty::LoyaltyAuditLog>, usize, usize), String> {
        let mut query =
            audit_logs::Entity::find().filter(audit_logs::Column::Module.eq(AUDIT_MODULE));

        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return Ok((Vec::new(), 0, 0));
            }
            query = query.filter(audit_logs::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(audit_logs::Column::StoreId.eq(store_id));
        }

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query
            .order_by_desc(audit_logs::Column::CreatedAt)
            .paginate(db, page_size);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let rows = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let user_ids: Vec<i32> = rows
            .iter()
            .map(|r| r.user_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let user_names = Self::user_names(db, user_ids).await?;

        let logs = rows
            .into_iter()
            .map(|row| dto_loyalty::LoyaltyAuditLog {
                id: row.id,
                module: row.module,
                action: row.action,
                entity_type: row.entity_type,
                entity_id: row.entity_id,
                store_id: row.store_id,
                user_id: row.user_id,
                user_name: user_names.get(&row.user_id).cloned(),
                description: row.description,
                metadata: row.metadata,
                created_at: row.created_at.to_rfc3339(),
            })
            .collect::<Vec<_>>();

        Ok((logs, total_items, total_pages))
    }

    async fn user_names(
        db: &DatabaseConnection,
        user_ids: Vec<i32>,
    ) -> Result<HashMap<i32, String>, String> {
        if user_ids.is_empty() {
            return Ok(HashMap::new());
        }

        Ok(users::Entity::find()
            .filter(users::Column::Id.is_in(user_ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|u| (u.id, u.full_name))
            .collect())
    }
}

pub struct AuditLogEntry<'a> {
    pub module: &'a str,
    pub action: &'a str,
    pub entity_type: &'a str,
    pub entity_id: Option<i32>,
    pub store_id: Option<i32>,
    pub user_id: i32,
    pub description: Option<String>,
    pub metadata: Option<serde_json::Value>,
}

impl LoyaltyRepository {
    // ==================== MEMBER: CREATE / UPDATE ====================

    /// Nomor keanggotaan unik milik owner (dipakai untuk cek konflik).
    pub fn is_duplicate_membership(error: &str) -> bool {
        error.contains("uq_customers_owner_membership_number")
    }

    /// Buat member (pelanggan) baru milik owner.
    ///
    /// Member dibuat sebagai baris `customers` dengan `is_member = true` agar
    /// POS yang sudah ada (checkout, kupon, dsb.) tetap kompatibel. Point awal
    /// (bila ada) dicatat sebagai ADJUSTMENT di ledger pada transaksi yang sama.
    pub async fn create_member(
        db: &DatabaseConnection,
        owner_id: i32,
        store_id: i32,
        created_by: i32,
        payload: &dto_loyalty::CreateMemberDto,
    ) -> Result<customers::Model, String> {
        use sea_orm::TransactionTrait;

        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = async {
            let now = Utc::now().fixed_offset();

            let membership_number = match clean(payload.membership_number.as_deref()) {
                Some(value) => {
                    let value = value.to_uppercase();
                    if Self::membership_number_exists(&txn, owner_id, &value, None).await? {
                        return Err(format!(
                            "Membership number \"{value}\" is already used by another member"
                        ));
                    }
                    value
                }
                None => Self::next_membership_number(&txn, owner_id).await?,
            };

            let initial_points = payload.initial_points.unwrap_or(Decimal::ZERO).round_dp(0);

            if initial_points < Decimal::ZERO {
                return Err("initial_points cannot be negative".to_string());
            }

            let customer = customers::ActiveModel {
                store_id: ActiveValue::Set(store_id),
                customer_code: ActiveValue::Set(membership_number.clone()),
                name: ActiveValue::Set(payload.name.trim().to_string()),
                phone: ActiveValue::Set(clean(payload.phone.as_deref()).unwrap_or_default()),
                email: ActiveValue::Set(clean(payload.email.as_deref()).unwrap_or_default()),
                address: ActiveValue::Set(clean(payload.address.as_deref()).unwrap_or_default()),
                gender: ActiveValue::Set(clean(payload.gender.as_deref()).unwrap_or_default()),
                date_of_birth: ActiveValue::NotSet,
                points: ActiveValue::Set(Some(Decimal::ZERO)),
                credit_limit: ActiveValue::Set(Some(Decimal::ZERO)),
                balance: ActiveValue::Set(Some(Decimal::ZERO)),
                is_active: ActiveValue::Set("true".to_string()),
                is_member: ActiveValue::Set(true),
                membership_tier_id: ActiveValue::Set(payload.membership_tier_id),
                owner_id: ActiveValue::Set(Some(owner_id)),
                membership_number: ActiveValue::Set(Some(membership_number)),
                member_since: ActiveValue::Set(Some(now)),
                member_notes: ActiveValue::Set(clean(payload.member_notes.as_deref())),
                created_at: ActiveValue::Set(Some(now)),
                updated_at: ActiveValue::Set(Some(now)),
                ..Default::default()
            }
            .insert(&txn)
            .await
            .map_err(|e| e.to_string())?;

            if initial_points > Decimal::ZERO {
                Self::record(
                    &txn,
                    LedgerEntry {
                        owner_id,
                        customer_id: customer.id,
                        store_id: Some(store_id),
                        transaction_type: POINT_TYPE_ADJUSTMENT,
                        direction: LedgerDirection::Credit,
                        points: initial_points,
                        reference_type: Some(dto_loyalty::REFERENCE_MANUAL),
                        reference_id: None,
                        order_id: None,
                        order_number: None,
                        description: Some("Initial member points".to_string()),
                        created_by: Some(created_by),
                        expires_at: None,
                    },
                )
                .await?;
            }

            Self::get_customer(&txn, customer.id)
                .await?
                .ok_or_else(|| "Member not found after insert".to_string())
        }
        .await;

        match result {
            Ok(customer) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(customer)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    /// Update parsial member.
    pub async fn update_member(
        db: &DatabaseConnection,
        owner_id: i32,
        existing: customers::Model,
        payload: &dto_loyalty::UpdateMemberDto,
    ) -> Result<customers::Model, String> {
        let mut active: customers::ActiveModel = existing.clone().into();

        if let Some(name) = payload.name.as_deref() {
            active.name = ActiveValue::Set(name.trim().to_string());
        }

        if let Some(phone) = &payload.phone {
            active.phone = ActiveValue::Set(clean(phone.as_deref()).unwrap_or_default());
        }

        if let Some(email) = &payload.email {
            active.email = ActiveValue::Set(clean(email.as_deref()).unwrap_or_default());
        }

        if let Some(address) = &payload.address {
            active.address = ActiveValue::Set(clean(address.as_deref()).unwrap_or_default());
        }

        if let Some(gender) = &payload.gender {
            active.gender = ActiveValue::Set(clean(gender.as_deref()).unwrap_or_default());
        }

        if let Some(notes) = &payload.member_notes {
            active.member_notes = ActiveValue::Set(clean(notes.as_deref()));
        }

        if let Some(is_active) = payload.is_active {
            active.is_active =
                ActiveValue::Set(if is_active { "true" } else { "false" }.to_string());
        }

        if let Some(tier) = payload.membership_tier_id {
            active.membership_tier_id = ActiveValue::Set(tier);
        }

        if let Some(number) = payload.membership_number.as_deref() {
            let number = number.trim().to_uppercase();
            if number.is_empty() {
                return Err("membership_number cannot be empty".to_string());
            }
            if Self::membership_number_exists(db, owner_id, &number, Some(existing.id)).await? {
                return Err(format!(
                    "Membership number \"{number}\" is already used by another member"
                ));
            }
            // Nomor keanggotaan juga menjadi kode pelanggan agar POS konsisten.
            active.membership_number = ActiveValue::Set(Some(number.clone()));
            active.customer_code = ActiveValue::Set(number);
        }

        active.updated_at = ActiveValue::Set(Some(Utc::now().fixed_offset()));

        active.update(db).await.map_err(|e| e.to_string())
    }
}

/// Nilai teks yang sudah dipangkas; teks kosong menjadi `None`.
pub fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Tier aktif milik owner (tier divalidasi ke owner agar member lintas toko
/// tidak memakai tier toko owner lain).
pub async fn find_owner_tier<C: ConnectionTrait>(
    db: &C,
    owner_id: i32,
    tier_id: i32,
) -> Result<Option<membership_tiers::Model>, String> {
    membership_tiers::Entity::find_by_id(tier_id)
        .filter(membership_tiers::Column::OwnerId.eq(owner_id))
        .filter(membership_tiers::Column::IsActive.eq(true))
        .one(db)
        .await
        .map_err(|e| e.to_string())
}

/// Tier aktif tertinggi dalam lingkup owner yang minimal poinnya tercapai.
pub async fn resolve_owner_tier_by_points<C: ConnectionTrait>(
    db: &C,
    owner_id: i32,
    points: Decimal,
) -> Result<Option<membership_tiers::Model>, String> {
    membership_tiers::Entity::find()
        .filter(membership_tiers::Column::OwnerId.eq(owner_id))
        .filter(membership_tiers::Column::IsActive.eq(true))
        .filter(membership_tiers::Column::MinPoints.lte(points))
        .order_by_desc(membership_tiers::Column::MinPoints)
        .one(db)
        .await
        .map_err(|e| e.to_string())
}

/// +1 bila baris menambah saldo, -1 bila mengurangi.
pub fn ledger_direction(transaction_type: &str) -> i32 {
    match transaction_type {
        POINT_TYPE_EARN | POINT_TYPE_ADJUSTMENT => 1,
        _ => -1,
    }
}

/// Awal hari (00:00) sebagai `DateTimeWithTimeZone` untuk batas filter tanggal.
fn start_of_day(day: NaiveDate) -> DateTimeWithTimeZone {
    let naive = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc).fixed_offset()
}

/// Awal hari berikutnya (eksklusif) sebagai `DateTimeWithTimeZone`.
fn start_of_next_day(day: NaiveDate) -> DateTimeWithTimeZone {
    let next = day.succ_opt().unwrap_or(day);
    start_of_day(next)
}
