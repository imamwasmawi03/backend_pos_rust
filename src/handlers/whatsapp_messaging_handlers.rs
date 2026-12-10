//! Endpoint HTTP template, broadcast, campaign, dan reminder WhatsApp.
//!
//! Semua handler meneruskan `AuthUser` ke service; `store_id` tidak pernah
//! dipakai tanpa validasi scope tenant di lapisan service.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_whatsapp_messaging as dto},
    handlers::api_error::{AppError, ServiceError},
    services::queue::QueuePublisher,
    services::whatsapp_messaging_service::WhatsAppMessagingService,
};

fn publisher(state: &AppState) -> Result<&QueuePublisher, AppError> {
    state
        .messaging
        .get()
        .ok_or_else(|| AppError::Unavailable("WhatsApp messaging queue is not available".into()))
}

fn respond<T: serde::Serialize>(result: Result<T, impl ServiceError>) -> Response {
    match result {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== TEMPLATES ====================

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/templates",
    params(dto::TemplateQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar template WhatsApp", body = dto::TemplateListOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn list_templates(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::TemplateQueryParams>,
) -> Response {
    respond(WhatsAppMessagingService::list_templates(&state.db, &user, &params).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/templates",
    request_body = dto::CreateTemplateDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Template dibuat", body = dto::TemplateResponse),
        (status = 400, description = "Validation error"),
        (status = 409, description = "Nama template sudah dipakai"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn create_template(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::CreateTemplateDto>,
) -> Response {
    respond(
        WhatsAppMessagingService::create_template(&state.db, &user, &payload)
            .await
            .map(|data| dto::TemplateResponse {
                status: "success".into(),
                message: "WhatsApp template created successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/templates/{template_id}",
    params(("template_id" = i32, Path, description = "ID template")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Detail template", body = dto::TemplateResponse),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn get_template(
    user: AuthUser,
    State(state): State<AppState>,
    Path(template_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::get_template(&state.db, &user, template_id)
            .await
            .map(|data| dto::TemplateResponse {
                status: "success".into(),
                message: "WhatsApp template fetched successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    put,
    path = "/api/web/whatsapp/templates/{template_id}",
    params(("template_id" = i32, Path, description = "ID template")),
    request_body = dto::UpdateTemplateDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Template diperbarui", body = dto::TemplateResponse),
        (status = 400, description = "Validation error"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn update_template(
    user: AuthUser,
    State(state): State<AppState>,
    Path(template_id): Path<i32>,
    Json(payload): Json<dto::UpdateTemplateDto>,
) -> Response {
    respond(
        WhatsAppMessagingService::update_template(&state.db, &user, template_id, &payload)
            .await
            .map(|data| dto::TemplateResponse {
                status: "success".into(),
                message: "WhatsApp template updated successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    delete,
    path = "/api/web/whatsapp/templates/{template_id}",
    params(("template_id" = i32, Path, description = "ID template")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Template dihapus", body = dto::MessagingResponseOutput),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn delete_template(
    user: AuthUser,
    State(state): State<AppState>,
    Path(template_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::delete_template(&state.db, &user, template_id)
            .await
            .map(|_| dto::MessagingResponseOutput {
                status: "success".into(),
                message: "WhatsApp template deleted".into(),
            }),
    )
}

// ==================== BROADCASTS ====================

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/broadcasts",
    params(dto::MessagingQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar broadcast", body = dto::BroadcastListOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn list_broadcasts(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::MessagingQueryParams>,
) -> Response {
    respond(WhatsAppMessagingService::list_broadcasts(&state.db, &user, &params).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/broadcasts",
    request_body = dto::CreateBroadcastDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Broadcast dibuat", body = dto::BroadcastResponse),
        (status = 400, description = "Validation error"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn create_broadcast(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::CreateBroadcastDto>,
) -> Response {
    respond(
        WhatsAppMessagingService::create_broadcast(
            &state.db,
            state.messaging.get(),
            &user,
            &payload,
        )
        .await
        .map(|data| dto::BroadcastResponse {
            status: "success".into(),
            message: "WhatsApp broadcast created successfully".into(),
            data,
        }),
    )
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/broadcasts/{broadcast_id}",
    params(("broadcast_id" = i32, Path, description = "ID broadcast")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Detail broadcast", body = dto::BroadcastResponse),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn get_broadcast(
    user: AuthUser,
    State(state): State<AppState>,
    Path(broadcast_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::get_broadcast(&state.db, &user, broadcast_id)
            .await
            .map(|data| dto::BroadcastResponse {
                status: "success".into(),
                message: "WhatsApp broadcast fetched successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    delete,
    path = "/api/web/whatsapp/broadcasts/{broadcast_id}",
    params(("broadcast_id" = i32, Path, description = "ID broadcast")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Broadcast dihapus", body = dto::MessagingResponseOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn delete_broadcast(
    user: AuthUser,
    State(state): State<AppState>,
    Path(broadcast_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::delete_broadcast(&state.db, &user, broadcast_id)
            .await
            .map(|_| dto::MessagingResponseOutput {
                status: "success".into(),
                message: "WhatsApp broadcast deleted".into(),
            }),
    )
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/broadcasts/{broadcast_id}/send",
    params(("broadcast_id" = i32, Path, description = "ID broadcast")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Broadcast diantrekan", body = dto::QueuedOutput),
        (status = 409, description = "Broadcast sudah selesai/dibatalkan"),
        (status = 503, description = "Antrean tidak tersedia"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn send_broadcast(
    user: AuthUser,
    State(state): State<AppState>,
    Path(broadcast_id): Path<i32>,
) -> Response {
    let queue = match publisher(&state) {
        Ok(queue) => queue,
        Err(error) => return error.into_response(),
    };
    respond(WhatsAppMessagingService::send_broadcast(&state.db, queue, &user, broadcast_id).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/broadcasts/{broadcast_id}/cancel",
    params(("broadcast_id" = i32, Path, description = "ID broadcast")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Broadcast dibatalkan", body = dto::MessagingResponseOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn cancel_broadcast(
    user: AuthUser,
    State(state): State<AppState>,
    Path(broadcast_id): Path<i32>,
) -> Response {
    respond(WhatsAppMessagingService::cancel_broadcast(&state.db, &user, broadcast_id).await)
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/broadcasts/{broadcast_id}/recipients",
    params(
        ("broadcast_id" = i32, Path, description = "ID broadcast"),
        dto::RecipientQueryParams,
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar penerima", body = dto::BroadcastRecipientListOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn list_broadcast_recipients(
    user: AuthUser,
    State(state): State<AppState>,
    Path(broadcast_id): Path<i32>,
    Query(params): Query<dto::RecipientQueryParams>,
) -> Response {
    respond(
        WhatsAppMessagingService::list_broadcast_recipients(
            &state.db,
            &user,
            broadcast_id,
            &params,
        )
        .await,
    )
}

// ==================== CAMPAIGNS ====================

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/campaigns",
    params(dto::MessagingQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar campaign", body = dto::CampaignListOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn list_campaigns(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::MessagingQueryParams>,
) -> Response {
    respond(WhatsAppMessagingService::list_campaigns(&state.db, &user, &params).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/campaigns",
    request_body = dto::CreateCampaignDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Campaign dibuat", body = dto::CampaignResponse),
        (status = 400, description = "Validation error"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn create_campaign(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::CreateCampaignDto>,
) -> Response {
    respond(
        WhatsAppMessagingService::create_campaign(
            &state.db,
            state.messaging.get(),
            &user,
            &payload,
        )
        .await
        .map(|data| dto::CampaignResponse {
            status: "success".into(),
            message: "WhatsApp campaign created successfully".into(),
            data,
        }),
    )
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/campaigns/{campaign_id}",
    params(("campaign_id" = i32, Path, description = "ID campaign")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Detail campaign", body = dto::CampaignResponse),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn get_campaign(
    user: AuthUser,
    State(state): State<AppState>,
    Path(campaign_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::get_campaign(&state.db, &user, campaign_id)
            .await
            .map(|data| dto::CampaignResponse {
                status: "success".into(),
                message: "WhatsApp campaign fetched successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    delete,
    path = "/api/web/whatsapp/campaigns/{campaign_id}",
    params(("campaign_id" = i32, Path, description = "ID campaign")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Campaign dihapus", body = dto::MessagingResponseOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn delete_campaign(
    user: AuthUser,
    State(state): State<AppState>,
    Path(campaign_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::delete_campaign(&state.db, &user, campaign_id)
            .await
            .map(|_| dto::MessagingResponseOutput {
                status: "success".into(),
                message: "WhatsApp campaign deleted".into(),
            }),
    )
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/campaigns/{campaign_id}/send",
    params(("campaign_id" = i32, Path, description = "ID campaign")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Campaign diantrekan", body = dto::QueuedOutput),
        (status = 409, description = "Campaign sudah selesai/dibatalkan"),
        (status = 503, description = "Antrean tidak tersedia"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn send_campaign(
    user: AuthUser,
    State(state): State<AppState>,
    Path(campaign_id): Path<i32>,
) -> Response {
    let queue = match publisher(&state) {
        Ok(queue) => queue,
        Err(error) => return error.into_response(),
    };
    respond(WhatsAppMessagingService::send_campaign(&state.db, queue, &user, campaign_id).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/campaigns/{campaign_id}/cancel",
    params(("campaign_id" = i32, Path, description = "ID campaign")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Campaign dibatalkan", body = dto::MessagingResponseOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn cancel_campaign(
    user: AuthUser,
    State(state): State<AppState>,
    Path(campaign_id): Path<i32>,
) -> Response {
    respond(WhatsAppMessagingService::cancel_campaign(&state.db, &user, campaign_id).await)
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/campaigns/{campaign_id}/recipients",
    params(
        ("campaign_id" = i32, Path, description = "ID campaign"),
        dto::RecipientQueryParams,
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar penerima", body = dto::CampaignRecipientListOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn list_campaign_recipients(
    user: AuthUser,
    State(state): State<AppState>,
    Path(campaign_id): Path<i32>,
    Query(params): Query<dto::RecipientQueryParams>,
) -> Response {
    respond(
        WhatsAppMessagingService::list_campaign_recipients(&state.db, &user, campaign_id, &params)
            .await,
    )
}

// ==================== REMINDERS ====================

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/reminders",
    params(dto::MessagingQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar reminder", body = dto::ReminderListOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn list_reminders(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::MessagingQueryParams>,
) -> Response {
    respond(WhatsAppMessagingService::list_reminders(&state.db, &user, &params).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/reminders",
    request_body = dto::CreateReminderDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Reminder dibuat", body = dto::ReminderResponse),
        (status = 400, description = "Validation error"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn create_reminder(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::CreateReminderDto>,
) -> Response {
    respond(
        WhatsAppMessagingService::create_reminder(&state.db, &user, &payload)
            .await
            .map(|data| dto::ReminderResponse {
                status: "success".into(),
                message: "WhatsApp reminder created successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/reminders/{reminder_id}",
    params(("reminder_id" = i32, Path, description = "ID reminder")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Detail reminder", body = dto::ReminderResponse),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn get_reminder(
    user: AuthUser,
    State(state): State<AppState>,
    Path(reminder_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::get_reminder(&state.db, &user, reminder_id)
            .await
            .map(|data| dto::ReminderResponse {
                status: "success".into(),
                message: "WhatsApp reminder fetched successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    put,
    path = "/api/web/whatsapp/reminders/{reminder_id}",
    params(("reminder_id" = i32, Path, description = "ID reminder")),
    request_body = dto::UpdateReminderDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Reminder diperbarui", body = dto::ReminderResponse),
        (status = 400, description = "Validation error"),
        (status = 409, description = "Reminder sedang diproses"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn update_reminder(
    user: AuthUser,
    State(state): State<AppState>,
    Path(reminder_id): Path<i32>,
    Json(payload): Json<dto::UpdateReminderDto>,
) -> Response {
    respond(
        WhatsAppMessagingService::update_reminder(&state.db, &user, reminder_id, &payload)
            .await
            .map(|data| dto::ReminderResponse {
                status: "success".into(),
                message: "WhatsApp reminder updated successfully".into(),
                data,
            }),
    )
}

#[utoipa::path(
    delete,
    path = "/api/web/whatsapp/reminders/{reminder_id}",
    params(("reminder_id" = i32, Path, description = "ID reminder")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Reminder dihapus", body = dto::MessagingResponseOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn delete_reminder(
    user: AuthUser,
    State(state): State<AppState>,
    Path(reminder_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppMessagingService::delete_reminder(&state.db, &user, reminder_id)
            .await
            .map(|_| dto::MessagingResponseOutput {
                status: "success".into(),
                message: "WhatsApp reminder deleted".into(),
            }),
    )
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/reminders/{reminder_id}/send",
    params(("reminder_id" = i32, Path, description = "ID reminder")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Reminder diantrekan", body = dto::QueuedOutput),
        (status = 409, description = "Reminder sudah dikirim/dibatalkan"),
        (status = 503, description = "Antrean tidak tersedia"),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn send_reminder(
    user: AuthUser,
    State(state): State<AppState>,
    Path(reminder_id): Path<i32>,
) -> Response {
    let queue = match publisher(&state) {
        Ok(queue) => queue,
        Err(error) => return error.into_response(),
    };
    respond(WhatsAppMessagingService::send_reminder(&state.db, queue, &user, reminder_id).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/reminders/{reminder_id}/cancel",
    params(("reminder_id" = i32, Path, description = "ID reminder")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Reminder dibatalkan", body = dto::MessagingResponseOutput),
    ),
    tag = "WhatsApp Messaging",
)]
pub async fn cancel_reminder(
    user: AuthUser,
    State(state): State<AppState>,
    Path(reminder_id): Path<i32>,
) -> Response {
    respond(WhatsAppMessagingService::cancel_reminder(&state.db, &user, reminder_id).await)
}
