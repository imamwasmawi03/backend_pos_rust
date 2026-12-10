use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_product;
use crate::helpers::upload::process_image;
use crate::repositories::category_repository::CategoryRepository;
use crate::repositories::product_repository::ProductRepository;
use crate::services::scope::{accessible_owner_ids, ensure_operational_store_allowed, ScopeError};

const NOT_FOUND_MSG: &str = "Product not found";
const MAX_PRODUCT_IMAGE_SIZE: usize = 5 * 1024 * 1024;
const ALLOWED_IMAGE_EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];
const UPLOAD_URL_PREFIX: &str = "/uploads/";

crate::feature_error! {
    pub enum ProductError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for ProductError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => ProductError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Product scope resolution failed: {}", e);
                ProductError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct ProductService;

impl ProductService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_product::CreateProductDto,
        image: Option<dto_product::ProductImageInput>,
    ) -> Result<dto_product::Product, ProductError> {
        payload.validate()?;

        let owner_id = resolve_write_owner(auth, payload.owner_id)?;
        ensure_non_negative_prices(payload.purchase_price, payload.selling_price)?;
        ensure_category_owned(db, payload.category_id, owner_id).await?;

        // Gambar diproses setelah validasi bisnis agar file tidak tersimpan
        // saat payload sebenarnya tidak valid.
        let (image_url, saved_filename) =
            resolve_image_for_create(payload.image_url.as_deref(), image).await?;

        let result = ProductRepository::create_product(db, owner_id, payload, image_url).await;

        match result {
            Ok(product) => Ok(product),
            Err(e) => {
                // Jangan tinggalkan file yatim jika insert database gagal.
                remove_local_upload(saved_filename.as_deref()).await;
                tracing::error!("Create product failed: {:?}", e);
                Err(ProductError::Internal(
                    "Failed to create product".to_string(),
                ))
            }
        }
    }

    // ==================== LIST (PAGINATION) ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_product::QueryParams,
    ) -> Result<(Vec<dto_product::Product>, usize, usize), ProductError> {
        let allowed_owners = accessible_owner_ids(db, auth).await.map_err(|e| {
            tracing::error!("Resolve owner scope failed: {}", e);
            ProductError::Internal("Failed to resolve owner scope".to_string())
        })?;

        // Bila filter toko dikirim, pastikan toko masih dalam lingkup user.
        // MANAGER memakai lingkup operasional (seluruh toko owner-nya) agar
        // bisa memilih produk toko asal saat membuat transfer stok.
        if let Some(store_id) = params.store_id {
            ensure_operational_store_allowed(db, auth, store_id).await?;
        }

        // `owner_id` hanya boleh dipakai SUPER_ADMIN untuk memfilter tenant.
        let filter_owner = if auth.is_global_scope() {
            params.owner_id
        } else {
            None
        };

        ProductRepository::get_all_products(db, params, allowed_owners.as_deref(), filter_owner)
            .await
            .map_err(|e| {
                tracing::error!("Get all products failed: {:?}", e);
                ProductError::Internal("Failed to get products".to_string())
            })
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_product::Product, ProductError> {
        let found = ProductRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get product by ID failed: {:?}", e);
                ProductError::Internal("Failed to get product".to_string())
            })?
            .ok_or_else(|| ProductError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_owner_readable(db, auth, found.owner_id).await?;

        Ok(found)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_product::UpdateProductDto,
        image: Option<dto_product::ProductImageInput>,
    ) -> Result<dto_product::Product, ProductError> {
        payload.validate()?;

        let existing = ProductRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get product by ID failed: {:?}", e);
                ProductError::Internal("Failed to get product".to_string())
            })?
            .ok_or_else(|| ProductError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_write_owner(auth, existing.owner_id)?;
        ensure_non_negative_prices(payload.purchase_price, payload.selling_price)?;

        let owner_id = existing.owner_id.ok_or_else(|| {
            ProductError::Conflict(
                "Product has no owner; run data migration before editing".to_string(),
            )
        })?;
        ensure_category_owned(db, payload.category_id, owner_id).await?;

        let old_image_url = existing.image_url.clone();
        let (new_image_url, saved_filename) =
            resolve_image_for_update(&existing, payload, image).await?;

        let result =
            ProductRepository::update_product(db, id, payload, new_image_url.clone()).await;

        match result {
            Ok(product) => {
                // Hapus file lama hanya setelah update database berhasil dan
                // gambarnya benar-benar diganti/dihapus.
                if old_image_url != new_image_url {
                    remove_local_upload_by_url(old_image_url.as_deref()).await;
                }
                Ok(product)
            }
            Err(e) => {
                remove_local_upload(saved_filename.as_deref()).await;
                tracing::error!("Update product failed: {:?}", e);
                if e == NOT_FOUND_MSG {
                    Err(ProductError::NotFound(e))
                } else {
                    Err(ProductError::Internal(
                        "Failed to update product".to_string(),
                    ))
                }
            }
        }
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), ProductError> {
        let existing = ProductRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get product by ID failed: {:?}", e);
                ProductError::Internal("Failed to get product".to_string())
            })?
            .ok_or_else(|| ProductError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_write_owner(auth, existing.owner_id)?;

        match ProductRepository::delete_product(db, id).await {
            Ok(0) => Err(ProductError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => {
                // Produk sudah tidak ada; file gambarnya tidak perlu disimpan.
                remove_local_upload_by_url(existing.image_url.as_deref()).await;
                Ok(())
            }
            Err(e) => {
                tracing::error!("Delete product failed: {:?}", e);
                // Pesan bisnis (produk sudah dipakai stok/riwayat) boleh terlihat.
                if e.starts_with("Product is already used")
                    || e.starts_with("Product has stock movement")
                    || e.starts_with("Product has sales history")
                {
                    Err(ProductError::Conflict(e))
                } else {
                    Err(ProductError::Internal(
                        "Failed to delete product".to_string(),
                    ))
                }
            }
        }
    }
}

// ==================== HELPERS ====================

/// Owner tujuan master data. OWNER selalu memakai identitas token;
/// SUPER_ADMIN wajib menyebut `owner_id`.
fn resolve_write_owner(
    auth: &AuthUser,
    requested_owner_id: Option<i32>,
) -> Result<i32, ProductError> {
    if auth.is_global_scope() {
        return requested_owner_id.ok_or_else(|| {
            ProductError::Validation("owner_id is required for SUPER_ADMIN".to_string())
        });
    }

    if auth.is_owner() {
        return Ok(auth.id);
    }

    Err(ProductError::Forbidden(
        "Forbidden: only OWNER can manage master products".to_string(),
    ))
}

/// Pastikan user boleh mengubah resource milik `owner_id`.
fn ensure_write_owner(auth: &AuthUser, owner_id: Option<i32>) -> Result<(), ProductError> {
    if auth.is_global_scope() {
        return Ok(());
    }

    if auth.is_owner() && owner_id == Some(auth.id) {
        return Ok(());
    }

    Err(ProductError::Forbidden(
        "Forbidden: product belongs to another owner".to_string(),
    ))
}

/// Pastikan user boleh membaca resource milik `owner_id`.
async fn ensure_owner_readable(
    db: &DatabaseConnection,
    auth: &AuthUser,
    owner_id: Option<i32>,
) -> Result<(), ProductError> {
    let allowed = accessible_owner_ids(db, auth).await.map_err(|e| {
        tracing::error!("Resolve owner scope failed: {}", e);
        ProductError::Internal("Failed to resolve owner scope".to_string())
    })?;

    match allowed {
        None => Ok(()),
        Some(ids) => {
            if owner_id.is_some_and(|id| ids.contains(&id)) {
                Ok(())
            } else {
                Err(ProductError::Forbidden(
                    "Forbidden: product is outside your access scope".to_string(),
                ))
            }
        }
    }
}

/// Kategori master harus dimiliki owner yang sama.
async fn ensure_category_owned(
    db: &DatabaseConnection,
    category_id: i32,
    owner_id: i32,
) -> Result<(), ProductError> {
    let category = CategoryRepository::get_by_id(db, category_id)
        .await
        .map_err(|e| {
            tracing::error!("Get category failed: {}", e);
            ProductError::Internal("Failed to validate category".to_string())
        })?
        .ok_or_else(|| ProductError::Validation("Category not found".to_string()))?;

    if category.owner_id != Some(owner_id) {
        return Err(ProductError::Validation(
            "Category does not belong to this owner".to_string(),
        ));
    }

    Ok(())
}

// ==================== IMAGE HELPERS ====================

/// Tentukan `image_url` saat create: file upload menang atas `image_url` manual.
async fn resolve_image_for_create(
    explicit_url: Option<&str>,
    image: Option<dto_product::ProductImageInput>,
) -> Result<(Option<String>, Option<String>), ProductError> {
    if let Some(image) = image {
        let filename = save_product_image(image).await?;
        return Ok((
            Some(format!("{UPLOAD_URL_PREFIX}{filename}")),
            Some(filename),
        ));
    }

    Ok((normalize_image_url(explicit_url), None))
}

/// Tentukan `image_url` saat update dengan urutan prioritas:
/// 1. file baru menang;
/// 2. `remove_image=true` menghapus gambar;
/// 3. `image_url` yang dikirim dipakai apa adanya;
/// 4. selain itu gambar lama dipertahankan.
async fn resolve_image_for_update(
    existing: &dto_product::Product,
    payload: &dto_product::UpdateProductDto,
    image: Option<dto_product::ProductImageInput>,
) -> Result<(Option<String>, Option<String>), ProductError> {
    if let Some(image) = image {
        let filename = save_product_image(image).await?;
        return Ok((
            Some(format!("{UPLOAD_URL_PREFIX}{filename}")),
            Some(filename),
        ));
    }

    if payload.remove_image {
        return Ok((None, None));
    }

    match payload.image_url.as_deref() {
        Some(url) => Ok((normalize_image_url(Some(url)), None)),
        None => Ok((existing.image_url.clone(), None)),
    }
}

/// Simpan & kompres gambar produk ke `public/uploads`, lalu kembalikan nama file.
async fn save_product_image(image: dto_product::ProductImageInput) -> Result<String, ProductError> {
    if image.bytes.is_empty() {
        return Err(ProductError::Validation("Image file is empty".to_string()));
    }

    if image.bytes.len() > MAX_PRODUCT_IMAGE_SIZE {
        return Err(ProductError::Validation(
            "Image size exceeds 5 MB".to_string(),
        ));
    }

    let extension = std::path::Path::new(&image.filename)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .ok_or_else(|| ProductError::Validation("Image file has no extension".to_string()))?;

    if !ALLOWED_IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        return Err(ProductError::Validation(
            "Only JPG, JPEG, and PNG images are allowed".to_string(),
        ));
    }

    process_image(image.bytes, image.filename, image.mime)
        .await
        .map_err(|e| ProductError::Validation(format!("Image upload failed: {e}")))
}

fn normalize_image_url(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Hapus file lokal berdasarkan `image_url` (`/uploads/<filename>`).
async fn remove_local_upload_by_url(image_url: Option<&str>) {
    let Some(filename) = image_url.and_then(|url| url.strip_prefix(UPLOAD_URL_PREFIX)) else {
        return;
    };

    remove_local_upload(Some(filename)).await;
}

/// Hapus file upload lokal dengan aman (tanpa path traversal).
async fn remove_local_upload(filename: Option<&str>) {
    let Some(filename) = filename else {
        return;
    };

    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        tracing::warn!(filename, "Skip removing suspicious upload path");
        return;
    }

    let path = crate::config::paths::upload_dir().join(filename);
    if let Err(e) = tokio::fs::remove_file(&path).await {
        // File mungkin sudah tidak ada; cukup catat, jangan gagalkan request.
        tracing::warn!(path = %path.display(), error = %e, "Failed to remove product image");
    }
}

fn ensure_non_negative_prices(
    purchase_price: Option<rust_decimal::Decimal>,
    selling_price: Option<rust_decimal::Decimal>,
) -> Result<(), ProductError> {
    if purchase_price.is_some_and(|v| v < rust_decimal::Decimal::ZERO)
        || selling_price.is_some_and(|v| v < rust_decimal::Decimal::ZERO)
    {
        return Err(ProductError::Validation(
            "Price cannot be negative".to_string(),
        ));
    }

    Ok(())
}
