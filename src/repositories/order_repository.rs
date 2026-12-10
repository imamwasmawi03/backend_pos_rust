use std::collections::HashMap;

use sea_orm::{
    ColumnTrait, Condition, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder,
};

use entity::{order_items, orders};

use crate::dtos::dto_order;

pub struct OrderRepository;

impl OrderRepository {
    // ==================== GET ALL ORDERS (PAGINATION) ====================

    pub async fn get_all_orders(
        db: &DatabaseConnection,
        params: &dto_order::QueryParams,
        allowed_store_ids: Option<&[i32]>,
        only_user_id: Option<i32>,
    ) -> Result<(Vec<dto_order::Order>, usize, usize), String> {
        let mut query = orders::Entity::find();

        // Search by order number, penerima, telepon, status, atau status pembayaran.
        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(orders::Column::OrderNumber.contains(&params.search))
                    .add(orders::Column::ShippingName.contains(&params.search))
                    .add(orders::Column::ShippingPhone.contains(&params.search))
                    .add(orders::Column::Status.contains(&params.search))
                    .add(orders::Column::PaymentStatus.contains(&params.search)),
            );
        }

        // Filter by store (jika tidak ada store_id, tampilkan semua).
        if let Some(store_id) = params.store_id {
            query = query.filter(orders::Column::StoreId.eq(store_id));
        }

        // Batas kepemilikan: `None` = tanpa batas, `Some(list)` = hanya toko tsb.
        if let Some(ids) = allowed_store_ids {
            query = query.filter(orders::Column::StoreId.is_in(ids.to_vec()));
        }

        // Kasir hanya melihat transaksi miliknya sendiri.
        if let Some(user_id) = only_user_id {
            query = query.filter(orders::Column::UserId.eq(user_id));
        }

        // Sorting direction.
        let order_direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        // Sorting column.
        let order_column = match params.order_by.to_lowercase().as_str() {
            "user_id" => orders::Column::UserId,
            "store_id" => orders::Column::StoreId,
            "order_number" => orders::Column::OrderNumber,
            "status" => orders::Column::Status,
            "subtotal" => orders::Column::Subtotal,
            "shipping_cost" => orders::Column::ShippingCost,
            "discount" => orders::Column::Discount,
            "total" => orders::Column::Total,
            "shipping_name" => orders::Column::ShippingName,
            "payment_status" => orders::Column::PaymentStatus,
            "created_at" => orders::Column::CreatedAt,
            "updated_at" => orders::Column::UpdatedAt,
            _ => orders::Column::Id,
        };

        // Id sebagai urutan kedua agar pagination stabil saat nilainya sama.
        query = query
            .order_by(order_column, order_direction.clone())
            .order_by(orders::Column::Id, order_direction);

        // Pagination.
        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        let paginator = query.paginate(db, page_size);

        // Total item dan total halaman dari satu query COUNT.
        let totals = paginator
            .num_items_and_pages()
            .await
            .map_err(|e| e.to_string())?;

        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        // Ambil item untuk semua order di halaman ini dengan satu query.
        let order_ids: Vec<i32> = models.iter().map(|o| o.id).collect();

        let item_models = order_items::Entity::find()
            .filter(order_items::Column::OrderId.is_in(order_ids))
            .order_by_asc(order_items::Column::Id)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        // Kelompokkan item berdasarkan order_id.
        let mut items_by_order: HashMap<i32, Vec<dto_order::OrderItem>> = HashMap::new();

        for item in item_models {
            items_by_order
                .entry(item.order_id)
                .or_default()
                .push(Self::to_item_dto(item));
        }

        let data = models
            .into_iter()
            .map(|order| {
                let items = items_by_order.remove(&order.id).unwrap_or_default();
                Self::to_dto(order, items)
            })
            .collect::<Vec<_>>();

        Ok((
            data,
            totals.number_of_items as usize,
            totals.number_of_pages as usize,
        ))
    }

    // ==================== HELPER: MODEL -> DTO ====================

    fn to_dto(order: orders::Model, items: Vec<dto_order::OrderItem>) -> dto_order::Order {
        dto_order::Order {
            id: order.id,
            user_id: order.user_id,
            store_id: order.store_id,
            order_number: order.order_number,
            status: order.status,
            subtotal: order.subtotal,
            shipping_cost: order.shipping_cost,
            discount: order.discount,
            discount_id: order.discount_id,
            discount_name: order.discount_name,
            customer_id: order.customer_id,
            member_discount: order.member_discount,
            membership_tier_name: order.membership_tier_name,
            points_earned: order.points_earned,
            tax_amount: order.tax_amount,
            service_charge: order.service_charge,
            total: order.total,
            shipping_name: order.shipping_name,
            shipping_phone: order.shipping_phone,
            shipping_address: order.shipping_address,
            payment_method_id: order.payment_method_id,
            payment_status: order.payment_status,
            created_at: order.created_at.map(|v| v.to_rfc3339()),
            updated_at: order.updated_at.map(|v| v.to_rfc3339()),
            items,
        }
    }

    fn to_item_dto(item: order_items::Model) -> dto_order::OrderItem {
        dto_order::OrderItem {
            id: item.id,
            order_id: item.order_id,
            product_id: item.product_id,
            product_name: item.product_name,
            price: item.price,
            qty: item.qty,
            subtotal: item.subtotal,
            created_at: item.created_at.map(|v| v.to_rfc3339()),
            updated_at: item.updated_at.map(|v| v.to_rfc3339()),
        }
    }
}
