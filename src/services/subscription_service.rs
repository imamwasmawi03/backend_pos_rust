use base64::Engine as _;
use chrono::Utc;
use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::dtos::dto_platform_qris as qris_dto;
use crate::dtos::dto_subscription as dto;
use crate::repositories::subscription_repository::SubscriptionRepository;
use crate::services::notification_service::NotificationService;
use crate::services::platform_qris_service::PlatformQrisService;

const CYCLE_MONTHLY: &str = "bulanan";
const CYCLE_YEARLY: &str = "tahunan";
/// Satu-satunya metode pembayaran langganan: QRIS dinamis platform.
const PAYMENT_METHOD_QRIS: &str = "QRIS";

#[derive(Debug)]
pub enum SubscriptionError {
    Validation(String),
    NotFound(String),
    Conflict(String),
    Internal(String),
}

impl SubscriptionError {
    pub fn message(&self) -> String {
        match self {
            SubscriptionError::Validation(m)
            | SubscriptionError::NotFound(m)
            | SubscriptionError::Conflict(m)
            | SubscriptionError::Internal(m) => m.clone(),
        }
    }
}

/// Ubah error validasi validator menjadi satu pesan yang ringkas.
fn validation_error(errors: validator::ValidationErrors) -> SubscriptionError {
    let details = errors
        .field_errors()
        .iter()
        .flat_map(|(field, errs)| {
            errs.iter().map(move |err| {
                let msg = err
                    .message
                    .as_ref()
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| format!("{} tidak valid", field));
                format!("{}: {}", field, msg)
            })
        })
        .collect::<Vec<_>>()
        .join(", ");
    SubscriptionError::Validation(format!("Validasi gagal: {}", details))
}

/// Normalisasi kode paket: huruf kecil, hanya alfanumerik/`_`/`-`.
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

/// Buang fitur kosong dan batasi panjang tiap fitur.
fn sanitize_features(features: &[String]) -> Result<Vec<String>, SubscriptionError> {
    let mut cleaned = Vec::with_capacity(features.len());
    for feature in features {
        let value = feature.trim();
        if value.is_empty() {
            continue;
        }
        if value.chars().count() > 200 {
            return Err(SubscriptionError::Validation(
                "Validasi gagal: fitur maksimal 200 karakter".to_string(),
            ));
        }
        cleaned.push(value.to_string());
    }
    Ok(cleaned)
}

/// Normalisasi siklus pembayaran (case-insensitive, terima `monthly`/`yearly`).
fn normalize_cycle(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bulanan" | "monthly" => Some(CYCLE_MONTHLY),
        "tahunan" | "yearly" | "annual" | "annualy" => Some(CYCLE_YEARLY),
        _ => None,
    }
}

/// Normalisasi metode pembayaran. Pembayaran langganan hanya lewat QRIS
/// dinamis platform, jadi metode lain ditolak agar modal pembayaran konsisten.
fn normalize_payment_method(raw: &str) -> Option<&'static str> {
    if raw.trim().eq_ignore_ascii_case(PAYMENT_METHOD_QRIS) {
        Some(PAYMENT_METHOD_QRIS)
    } else {
        None
    }
}

pub struct SubscriptionService;

impl SubscriptionService {
    // ==================== PLANS ====================

    pub async fn list_plans(
        db: &DatabaseConnection,
    ) -> Result<Vec<dto::PlanItem>, SubscriptionError> {
        SubscriptionRepository::list_plans(db).await.map_err(|e| {
            tracing::error!("List subscription plans failed: {:?}", e);
            SubscriptionError::Internal(e)
        })
    }

    // ==================== OVERVIEW ====================

    pub async fn get_overview(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
    ) -> Result<dto::SubscriptionOverview, SubscriptionError> {
        // Langganan melekat pada akun (owner). SUPER_ADMIN tanpa owner -> kosong.
        let Some(owner_id) = owner_id else {
            return Ok(dto::SubscriptionOverview {
                current: None,
                invoices: Vec::new(),
            });
        };

        SubscriptionRepository::get_overview(db, owner_id)
            .await
            .map_err(|e| {
                tracing::error!("Get subscription overview failed: {:?}", e);
                SubscriptionError::Internal(e)
            })
    }

    // ==================== SUBSCRIBE ====================

    pub async fn subscribe(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        payload: &dto::SubscribeDto,
    ) -> Result<dto::SubscribeResult, SubscriptionError> {
        payload.validate().map_err(validation_error)?;

        let owner_id = owner_id.ok_or_else(|| {
            SubscriptionError::Validation(
                "Validasi gagal: langganan hanya tersedia untuk akun owner".to_string(),
            )
        })?;

        let cycle = normalize_cycle(&payload.billing_cycle).ok_or_else(|| {
            SubscriptionError::Validation(
                "Validasi gagal: periode harus 'bulanan' atau 'tahunan'".to_string(),
            )
        })?;

        let payment_method =
            normalize_payment_method(&payload.payment_method).ok_or_else(|| {
                SubscriptionError::Validation(
                    "Validasi gagal: pembayaran langganan hanya mendukung QRIS dinamis".to_string(),
                )
            })?;

        let code = payload.plan_id.trim().to_ascii_lowercase();
        let plan = SubscriptionRepository::find_plan_by_code(db, &code)
            .await
            .map_err(|e| {
                tracing::error!("Find subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })?
            .ok_or_else(|| {
                SubscriptionError::NotFound(format!("Paket '{}' tidak ditemukan", payload.plan_id))
            })?;

        let invoice = SubscriptionRepository::subscribe(db, owner_id, &plan, cycle, payment_method)
            .await
            .map_err(|e| {
                tracing::error!("Subscribe failed: {:?}", e);
                SubscriptionError::Internal(e)
            })?;

        // Ambil ulang ringkasan agar konsisten dengan data tersimpan. Tagihan
        // baru masih PENDING, jadi `current` boleh None (belum berlangganan).
        let overview = SubscriptionRepository::get_overview(db, owner_id)
            .await
            .map_err(SubscriptionError::Internal)?;

        let current = overview.current.clone();

        let invoice_item = dto::InvoiceItem {
            id: invoice.id,
            invoice_number: invoice.invoice_number.clone(),
            date: invoice.created_at.date_naive().to_string(),
            plan_name: plan.name.clone(),
            billing_cycle: cycle.to_string(),
            base_amount: invoice.base_amount,
            tax_amount: invoice.tax_amount,
            total_amount: invoice.total_amount,
            payment_status: invoice.payment_status.clone(),
        };

        // Notifikasi platform untuk seluruh SUPER_ADMIN (best-effort).
        NotificationService::notify_super_admins(
            db,
            "SUBSCRIPTION",
            "Pembayaran langganan menunggu konfirmasi",
            format!(
                "Owner #{} memilih paket {} ({}). Invoice {} menunggu pembayaran QRIS.",
                owner_id, plan.name, cycle, invoice.invoice_number
            ),
            Some("/subscribers"),
        )
        .await;

        // Notifikasi tagihan untuk owner (best-effort).
        NotificationService::notify_user(
            db,
            owner_id,
            "SUBSCRIPTION",
            "Tagihan langganan dibuat",
            format!(
                "Invoice {} untuk paket {} ({}). Status pembayaran: {}.",
                invoice.invoice_number, plan.name, cycle, invoice.payment_status
            ),
            Some("/subscribe"),
        )
        .await;

        Ok(dto::SubscribeResult {
            current,
            invoice: invoice_item,
            overview,
        })
    }

    /// Konfirmasi pembayaran tagihan langganan (SUPER_ADMIN).
    ///
    /// Setelah dikonfirmasi, paket aktif dan masa aktif dihitung ulang dari
    /// waktu konfirmasi.
    pub async fn confirm(
        db: &DatabaseConnection,
        subscription_id: i32,
    ) -> Result<dto::ActiveSubscription, SubscriptionError> {
        let invoice = SubscriptionRepository::confirm(db, subscription_id)
            .await
            .map_err(|e| {
                let message = e.to_string();
                if message.contains("tidak ditemukan") {
                    SubscriptionError::NotFound(message)
                } else {
                    tracing::error!("Confirm subscription failed: {message}");
                    SubscriptionError::Internal(message)
                }
            })?;

        let plan = SubscriptionRepository::find_plan_by_id(db, invoice.plan_id)
            .await
            .map_err(|e| {
                tracing::error!("Find subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })?
            .ok_or_else(|| {
                SubscriptionError::NotFound(format!(
                    "Paket dengan id {} tidak ditemukan",
                    invoice.plan_id
                ))
            })?;

        let period_days = if invoice.billing_cycle == CYCLE_YEARLY {
            365
        } else {
            30
        };
        let period_end = invoice.period_end.unwrap_or(invoice.created_at);
        let days_left = (period_end.date_naive() - Utc::now().date_naive())
            .num_days()
            .max(0);

        // Notifikasi hasil konfirmasi untuk owner (best-effort).
        NotificationService::notify_user(
            db,
            invoice.owner_id,
            "SUBSCRIPTION",
            "Pembayaran langganan dikonfirmasi",
            format!(
                "Invoice {} lunas. Paket {} ({}) aktif sampai {}.",
                invoice.invoice_number,
                plan.name,
                invoice.billing_cycle,
                period_end.format("%Y-%m-%d")
            ),
            Some("/subscribe"),
        )
        .await;

        Ok(dto::ActiveSubscription {
            plan_id: plan.code,
            plan_name: plan.name,
            billing_cycle: invoice.billing_cycle,
            period_end: period_end.to_rfc3339(),
            days_left,
            period_days,
        })
    }

    // ==================== QRIS PEMBAYARAN ====================

    /// QR dinamis untuk modal pembayaran di halaman `/subscribe`.
    ///
    /// Nominal QR = total tagihan (harga paket sesuai siklus + PPN), sama
    /// persis dengan nilai yang disimpan saat `subscribe` dipanggil.
    /// `Ok(None)` bila SUPER_ADMIN belum mengunggah/mengaktifkan QRIS.
    pub async fn qris_preview(
        db: &DatabaseConnection,
        plan_code: &str,
        billing_cycle: &str,
    ) -> Result<Option<qris_dto::SubscribeQris>, SubscriptionError> {
        let cycle = normalize_cycle(billing_cycle).ok_or_else(|| {
            SubscriptionError::Validation(
                "Validasi gagal: periode harus 'bulanan' atau 'tahunan'".to_string(),
            )
        })?;

        let code = plan_code.trim().to_ascii_lowercase();
        if code.is_empty() {
            return Err(SubscriptionError::Validation(
                "Validasi gagal: paket wajib dipilih".to_string(),
            ));
        }

        let plan = SubscriptionRepository::find_plan_by_code(db, &code)
            .await
            .map_err(|e| {
                tracing::error!("Find subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })?
            .ok_or_else(|| {
                SubscriptionError::NotFound(format!("Paket '{}' tidak ditemukan", plan_code))
            })?;

        let quote = crate::repositories::subscription_repository::quote(&plan, cycle);

        let Some(qris) = PlatformQrisService::build_dynamic(db, Decimal::from(quote.total_amount))
            .await
            .map_err(|e| {
                tracing::error!("Build subscription QRIS failed: {e}");
                SubscriptionError::Internal(e)
            })?
        else {
            return Ok(None);
        };

        let image_base64 = base64::engine::general_purpose::STANDARD.encode(qris.png);

        Ok(Some(qris_dto::SubscribeQris {
            plan_id: plan.code,
            plan_name: plan.name,
            billing_cycle: cycle.to_string(),
            base_amount: quote.base_amount,
            tax_amount: quote.tax_amount,
            total_amount: quote.total_amount,
            merchant_name: qris.merchant_name,
            image_base64,
            payment_method: PAYMENT_METHOD_QRIS.to_string(),
        }))
    }

    // ==================== ADMIN: PLAN MANAGEMENT ====================

    /// Daftar semua paket (termasuk non-aktif) untuk SUPER_ADMIN.
    pub async fn admin_list_plans(
        db: &DatabaseConnection,
    ) -> Result<Vec<dto::AdminPlanItem>, SubscriptionError> {
        SubscriptionRepository::admin_list_plans(db)
            .await
            .map_err(|e| {
                tracing::error!("Admin list subscription plans failed: {:?}", e);
                SubscriptionError::Internal(e)
            })
    }

    /// Buat paket baru. Harga dan daftar fitur langsung dipakai halaman langganan.
    pub async fn admin_create_plan(
        db: &DatabaseConnection,
        payload: &dto::CreatePlanDto,
    ) -> Result<dto::AdminPlanItem, SubscriptionError> {
        payload.validate().map_err(validation_error)?;
        sanitize_features(&payload.features)?;

        let code = normalize_code(&payload.code).ok_or_else(|| {
            SubscriptionError::Validation(
                "Validasi gagal: kode paket harus 2-50 karakter dan hanya boleh berisi huruf, angka, '-' atau '_'".to_string(),
            )
        })?;

        let exists = SubscriptionRepository::code_exists(db, &code)
            .await
            .map_err(|e| {
                tracing::error!("Check subscription plan code failed: {:?}", e);
                SubscriptionError::Internal(e)
            })?;
        if exists {
            return Err(SubscriptionError::Conflict(format!(
                "Kode paket '{}' sudah digunakan",
                code
            )));
        }

        SubscriptionRepository::create_plan(db, payload, &code)
            .await
            .map_err(|e| {
                tracing::error!("Create subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })
    }

    /// Perbarui paket: harga dapat diubah dan fitur dapat ditambah/dikurangi.
    pub async fn admin_update_plan(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto::UpdatePlanDto,
    ) -> Result<dto::AdminPlanItem, SubscriptionError> {
        payload.validate().map_err(validation_error)?;
        sanitize_features(&payload.features)?;

        let plan = SubscriptionRepository::find_plan_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Find subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })?
            .ok_or_else(|| {
                SubscriptionError::NotFound(format!("Paket dengan id {} tidak ditemukan", id))
            })?;

        SubscriptionRepository::update_plan(db, plan, payload)
            .await
            .map_err(|e| {
                tracing::error!("Update subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })
    }

    /// Nonaktifkan paket. Paket non-aktif tidak tampil di halaman langganan,
    /// tetapi riwayat tagihan lama tetap valid.
    pub async fn admin_deactivate_plan(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<dto::AdminPlanItem, SubscriptionError> {
        let plan = SubscriptionRepository::find_plan_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Find subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })?
            .ok_or_else(|| {
                SubscriptionError::NotFound(format!("Paket dengan id {} tidak ditemukan", id))
            })?;

        SubscriptionRepository::deactivate_plan(db, plan)
            .await
            .map_err(|e| {
                tracing::error!("Deactivate subscription plan failed: {:?}", e);
                SubscriptionError::Internal(e)
            })
    }
}
