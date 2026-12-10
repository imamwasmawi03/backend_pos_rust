use std::str::FromStr;

use axum::{
    extract::{FromRequest, Json, Multipart, Path, Query, Request, State},
    http::{header::CONTENT_TYPE, StatusCode},
    response::{IntoResponse, Response},
};
use rust_decimal::Decimal;

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_product,
    handlers::api_error::ServiceError, services::product_service::ProductService,
};

// ==================== MULTIPART SUPPORT ====================
//
// Endpoint create/update menerima dua bentuk body:
// - `application/json` (perilaku lama, `image_url` opsional)
// - `multipart/form-data` (field teks + file `image`/`file` opsional)

#[derive(Default)]
struct ProductForm {
    store_id: Option<i32>,
    owner_id: Option<i32>,
    category_id: Option<i32>,
    name: Option<String>,
    sku: Option<String>,
    barcode: Option<String>,
    purchase_price: Option<Decimal>,
    selling_price: Option<Decimal>,
    image_url: Option<String>,
    remove_image: bool,
    image: Option<dto_product::ProductImageInput>,
}

impl ProductForm {
    fn into_create(self) -> Result<dto_product::CreateProductDto, String> {
        Ok(dto_product::CreateProductDto {
            store_id: self.store_id,
            owner_id: self.owner_id,
            category_id: require_field(self.category_id, "category_id")?,
            name: require_field(self.name, "name")?,
            sku: require_field(self.sku, "sku")?,
            barcode: require_field(self.barcode, "barcode")?,
            purchase_price: self.purchase_price,
            selling_price: self.selling_price,
            image_url: self.image_url,
        })
    }

    fn into_update(self) -> Result<dto_product::UpdateProductDto, String> {
        Ok(dto_product::UpdateProductDto {
            category_id: require_field(self.category_id, "category_id")?,
            name: require_field(self.name, "name")?,
            sku: require_field(self.sku, "sku")?,
            barcode: require_field(self.barcode, "barcode")?,
            purchase_price: self.purchase_price,
            selling_price: self.selling_price,
            image_url: self.image_url,
            remove_image: self.remove_image,
        })
    }
}

fn require_field<T>(value: Option<T>, field: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("Field '{field}' is required"))
}

fn is_multipart(request: &Request) -> bool {
    request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("multipart/form-data"))
}

fn bad_request(message: impl Into<String>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(dto_product::ResponseOutput {
            status: "error".to_string(),
            message: message.into(),
        }),
    )
        .into_response()
}

async fn parse_multipart_form(state: &AppState, request: Request) -> Result<ProductForm, String> {
    let mut multipart = Multipart::from_request(request, state)
        .await
        .map_err(|e| format!("Invalid multipart request: {e}"))?;

    let mut form = ProductForm::default();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| format!("Failed to read multipart form: {e}"))?
    {
        let field_name = field.name().unwrap_or("").to_string();

        if field_name == "image" || field_name == "file" {
            let filename = field.file_name().unwrap_or("").to_string();
            let mime = field.content_type().unwrap_or("").to_string();
            let bytes = field
                .bytes()
                .await
                .map_err(|e| format!("Failed to read field '{field_name}': {e}"))?;

            if !bytes.is_empty() {
                form.image = Some(dto_product::ProductImageInput {
                    bytes,
                    filename,
                    mime,
                });
            }
            continue;
        }

        let text = field
            .text()
            .await
            .map_err(|e| format!("Failed to read field '{field_name}': {e}"))?;

        match field_name.as_str() {
            "store_id" => form.store_id = parse_optional_i32("store_id", &text)?,
            "owner_id" => form.owner_id = parse_optional_i32("owner_id", &text)?,
            "category_id" => form.category_id = parse_optional_i32("category_id", &text)?,
            "name" => form.name = Some(text),
            "sku" => form.sku = Some(text),
            "barcode" => form.barcode = Some(text),
            "purchase_price" => {
                form.purchase_price = parse_optional_decimal("purchase_price", &text)?
            }
            "selling_price" => form.selling_price = parse_optional_decimal("selling_price", &text)?,
            "image_url" => form.image_url = Some(text),
            "remove_image" => form.remove_image = parse_bool(&text),
            _ => {}
        }
    }

    Ok(form)
}

fn parse_optional_i32(field: &str, value: &str) -> Result<Option<i32>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }

    value
        .parse::<i32>()
        .map(Some)
        .map_err(|_| format!("Field '{field}' must be a valid integer"))
}

fn parse_optional_decimal(field: &str, value: &str) -> Result<Option<Decimal>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }

    Decimal::from_str(value)
        .or_else(|_| Decimal::from_scientific(value))
        .map(Some)
        .map_err(|_| format!("Field '{field}' must be a valid decimal number"))
}

fn parse_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

// ==================== CREATE PRODUCT ====================

#[utoipa::path(
    post,
    path = "/api/web/product",
    request_body(
        content = dto_product::CreateProductDto,
        description = "application/json atau multipart/form-data. Pada multipart, file gambar opsional dikirim lewat field `image` (JPG/PNG, maks 5 MB)."
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Product created successfully", body = dto_product::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_product::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_product::ResponseOutput),
    ),
    tag = "Product",
)]
pub async fn create_product(
    user: AuthUser,
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let (payload, image) = if is_multipart(&request) {
        match parse_multipart_form(&state, request).await {
            Ok(form) => {
                let image = form.image.clone();
                match form.into_create() {
                    Ok(payload) => (payload, image),
                    Err(message) => return bad_request(message),
                }
            }
            Err(message) => return bad_request(message),
        }
    } else {
        match Json::<dto_product::CreateProductDto>::from_request(request, &state).await {
            Ok(Json(payload)) => (payload, None),
            Err(rejection) => return rejection.into_response(),
        }
    };

    match ProductService::create(&state.db, &user, &payload, image).await {
        Ok(product) => (
            StatusCode::CREATED,
            Json(dto_product::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Product created successfully".to_string(),
                product: Some(product),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create product failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE PRODUCT ====================

#[utoipa::path(
    put,
    path = "/api/web/product/{id}",
    params(("id" = i32, Path, description = "Product ID")),
    request_body(
        content = dto_product::UpdateProductDto,
        description = "application/json atau multipart/form-data. Kirim file `image` untuk mengganti gambar, atau `remove_image=true` untuk menghapusnya."
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Product updated successfully", body = dto_product::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_product::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Product not found", body = dto_product::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_product::ResponseUpdateOutput),
    ),
    tag = "Product",
)]
pub async fn update_product(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let (payload, image) = if is_multipart(&request) {
        match parse_multipart_form(&state, request).await {
            Ok(form) => {
                let image = form.image.clone();
                match form.into_update() {
                    Ok(payload) => (payload, image),
                    Err(message) => return bad_request(message),
                }
            }
            Err(message) => return bad_request(message),
        }
    } else {
        match Json::<dto_product::UpdateProductDto>::from_request(request, &state).await {
            Ok(Json(payload)) => (payload, None),
            Err(rejection) => return rejection.into_response(),
        }
    };

    match ProductService::update(&state.db, &user, id, &payload, image).await {
        Ok(product) => (
            StatusCode::OK,
            Json(dto_product::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Product updated successfully".to_string(),
                product: Some(product),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update product failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE PRODUCT ====================

#[utoipa::path(
    delete,
    path = "/api/web/product/{id}",
    params(("id" = i32, Path, description = "Product ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Product deleted successfully", body = dto_product::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Product not found", body = dto_product::ResponseOutput),
        (status = 409, description = "Product still used by stock", body = dto_product::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_product::ResponseOutput),
    ),
    tag = "Product",
)]
pub async fn delete_product(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match ProductService::delete(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_product::ResponseOutput {
                status: "success".to_string(),
                message: "Product deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete product failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ALL PRODUCTS ====================

#[utoipa::path(
    get,
    path = "/api/web/product",
    params(dto_product::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all products", body = dto_product::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_product::PaginatedOutput),
    ),
    tag = "Product",
)]
pub async fn get_all_products(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_product::QueryParams>,
) -> Response {
    match ProductService::list(&state.db, &user, &params).await {
        Ok((products, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_product::PaginatedOutput {
                status: "success".to_string(),
                data: products,
                pagination: dto_product::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get products failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET PRODUCT BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/product/{id}",
    params(("id" = i32, Path, description = "Product ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Product retrieved successfully", body = dto_product::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Product not found", body = dto_product::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_product::ResponseUpdateOutput),
    ),
    tag = "Product",
)]
pub async fn get_product_by_id(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match ProductService::get_by_id(&state.db, &user, id).await {
        Ok(product) => (
            StatusCode::OK,
            Json(dto_product::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Product retrieved successfully".to_string(),
                product: Some(product),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get product by ID failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}
