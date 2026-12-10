// src/repositories/api_key_repository.rs
use chrono::Utc;
use entity::api_keys;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DeleteResult,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
};

use crate::dtos::dto_api_key;

pub struct ApiKeyRepository;

impl ApiKeyRepository {
    pub async fn create_apikey(
        db: &DatabaseConnection,
        payload: &dto_api_key::CreateApiKeyDto,
    ) -> Result<(), String> {
        let model = api_keys::ActiveModel {
            api_key_value: ActiveValue::Set(payload.api_key_value.clone()),
            ip_address: ActiveValue::Set(payload.ip_address.clone()),
            status_active: ActiveValue::Set(payload.status_active.clone()),
            created_at: ActiveValue::Set(Some(Utc::now().into())),
            updated_at: ActiveValue::Set(Some(Utc::now().into())),
            ..Default::default()
        };
        model.insert(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn update_apikey(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_api_key::UpdateApiKeyDto,
    ) -> Result<dto_api_key::ManageApiKey, String> {
        let existing = api_keys::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("API Key not found")?;

        let mut model: api_keys::ActiveModel = existing.into();
        model.api_key_value = ActiveValue::Set(payload.api_key_value.clone());
        model.ip_address = ActiveValue::Set(payload.ip_address.clone());
        model.status_active = ActiveValue::Set(payload.status_active.clone());
        model.updated_at = ActiveValue::Set(Some(Utc::now().into()));

        let updated = model.update(db).await.map_err(|e| e.to_string())?;

        Ok(dto_api_key::ManageApiKey {
            id: updated.id,
            api_key_value: updated.api_key_value,
            ip_address: updated.ip_address,
            status_active: updated.status_active,
            created_at: updated
                .created_at
                .map(|d| d.to_string())
                .unwrap_or_default(),
            updated_at: updated
                .updated_at
                .map(|d| d.to_string())
                .unwrap_or_default(),
        })
    }

    pub async fn get_all_apikeys(
        db: &DatabaseConnection,
        params: &dto_api_key::QueryParams,
    ) -> Result<(Vec<dto_api_key::ManageApiKey>, usize, usize), String> {
        let mut query = api_keys::Entity::find();

        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(api_keys::Column::ApiKeyValue.contains(&params.search))
                    .add(api_keys::Column::IpAddress.contains(&params.search)),
            );
        }

        let order_direction = if params.order_direction.to_lowercase() == "desc" {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "api_key_value" => query.order_by(api_keys::Column::ApiKeyValue, order_direction),
            "ip_address" => query.order_by(api_keys::Column::IpAddress, order_direction),
            "created_at" => query.order_by(api_keys::Column::CreatedAt, order_direction),
            _ => query.order_by_asc(api_keys::Column::Id),
        };

        let paginator = query.paginate(db, params.page_size as u64);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let apikeys = paginator
            .fetch_page(params.page.saturating_sub(1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|apikey| dto_api_key::ManageApiKey {
                id: apikey.id,
                api_key_value: apikey.api_key_value,
                ip_address: apikey.ip_address,
                status_active: apikey.status_active,
                created_at: apikey.created_at.map(|d| d.to_string()).unwrap_or_default(),
                updated_at: apikey.updated_at.map(|d| d.to_string()).unwrap_or_default(),
            })
            .collect();

        Ok((apikeys, total_items, total_pages))
    }

    pub async fn delete_apikey(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        let result: DeleteResult = api_keys::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(result.rows_affected)
    }

    pub async fn find_by_api_key(
        db: &DatabaseConnection,
        key: &str,
    ) -> Result<Option<api_keys::Model>, sea_orm::DbErr> {
        api_keys::Entity::find()
            .filter(api_keys::Column::ApiKeyValue.eq(key))
            .one(db)
            .await
    }
}
