use axum::{middleware, response::Redirect, routing::get, Router};
use tower_cookies::CookieManagerLayer;
use tower_http::services::ServeDir;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

use crate::config::api_key::api_key_middleware;
use crate::config::openapi::ApiDoc;
use crate::dtos::dto_app_state::AppState;
use crate::helpers::security::cors_layer;
use crate::middlewares;
use crate::routes;

pub fn build_app(state: AppState) -> Router {
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi()).split_for_parts();

    // ---------- public routes ----------
    // Semua endpoint public wajib menyertakan API key (`x-api-key`),
    // sesuai security scheme `api_key` di OpenAPI.
    let public_router: Router<AppState> = Router::new()
        .merge(routes::auth_routes::auth_routes())
        .merge(routes::refresh_token_routes::refresh_token_routes())
        .merge(routes::email_routes::email_routes())
        .merge(routes::register_routes::register_routes())
        .merge(routes::password_reset_routes::password_reset_routes())
        .merge(routes::email_verification_routes::email_verification_routes())
        .merge(routes::landing_routes::public_landing_routes())
        .layer(middleware::from_fn(api_key_middleware));

    router
        // ---------- guarded routes ----------
        .merge(routes::apikey_routes::apikey_routes())
        .merge(routes::user_routes::user_routes())
        .merge(routes::attendance_routes::attendance_routes())
        .merge(routes::complaint_routes::complaint_routes())
        .merge(routes::notification_routes::notification_routes())
        .merge(routes::store_routes::store_routes())
        .merge(routes::store_setting_routes::store_setting_routes())
        .merge(routes::store_qris_routes::store_qris_routes())
        .merge(routes::store_qris_routes::store_qris_pos_routes())
        .merge(routes::store_expense_routes::store_expense_routes())
        .merge(routes::category_routes::category_routes())
        .merge(routes::debt_routes::debt_routes())
        .merge(routes::payment_method_routes::payment_method_routes())
        .merge(routes::discount_routes::discount_routes())
        .merge(routes::membership_tier_routes::membership_tier_routes())
        .merge(routes::product_routes::product_routes())
        .merge(routes::customer_routes::customer_routes())
        .merge(routes::recognition_routes::recognition_routes())
        .merge(routes::employee_routes::employee_routes())
        .merge(routes::cart_routes::cart_routes())
        .merge(routes::cash_routes::cash_routes())
        .merge(routes::return_routes::return_routes())
        .merge(routes::supplier_routes::supplier_routes())
        .merge(routes::loyalty_routes::loyalty_routes())
        .merge(routes::change_password_routes::change_password_routes())
        .merge(routes::stock_routes::stock_routes())
        .merge(routes::stock_transfer_routes::stock_transfer_routes())
        .merge(routes::store_product_routes::store_product_routes())
        .merge(routes::checkout_routes::checkout_routes())
        .merge(routes::order_routes::order_routes())
        .merge(routes::dashboard_routes::dashboard_routes())
        .merge(routes::report_routes::report_routes())
        .merge(routes::owner_report_routes::owner_report_routes())
        .merge(routes::subscription_routes::subscription_routes())
        .merge(routes::subscription_routes::subscription_plan_admin_routes())
        .merge(routes::platform_qris_routes::platform_qris_admin_routes())
        .merge(routes::feature_routes::feature_routes())
        .merge(routes::feature_routes::feature_admin_routes())
        .merge(routes::super_admin_routes::super_admin_routes())
        .merge(routes::whatsapp_routes::whatsapp_routes())
        .merge(routes::whatsapp_messaging_routes::whatsapp_messaging_routes())
        .merge(routes::whatsapp_order_routes::whatsapp_order_routes())
        .route_layer(middleware::from_fn(middlewares::guards::guard))
        .merge(public_router)
        .route("/", get(|| async { Redirect::temporary("/swagger-ui/") }))
        .layer(CookieManagerLayer::new())
        .layer(axum::extract::Extension(state.clone()))
        // .layer(cors)
        .with_state(state)
        .layer(cors_layer())
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", api))
        .fallback_service(
            ServeDir::new(crate::config::paths::public_dir())
                .append_index_html_on_directories(false),
        )
}
