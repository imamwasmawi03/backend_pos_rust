use chrono::Utc;
use entity::{
    cart_items, carts, customers, discounts, order_items, orders, payments, products,
    store_products, stores,
};
use rust_decimal::Decimal;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, DatabaseTransaction,
    EntityTrait, QueryFilter, QuerySelect, TransactionTrait,
};
use std::collections::HashMap;

use crate::dtos::dto_checkout;
use crate::dtos::dto_debt;
use crate::dtos::dto_loyalty::{self, POINT_TYPE_EARN, POINT_TYPE_REDEEM};
use crate::repositories::cash_repository::CashRepository;
use crate::repositories::debt_repository::DebtRepository;
use crate::repositories::discount_repository::DiscountRepository;
use crate::repositories::loyalty_repository::{
    find_owner_tier, resolve_owner_tier_by_points, LedgerDirection, LedgerEntry, LoyaltyRepository,
};

pub struct CheckoutRepository;

impl CheckoutRepository {
    // ==================== CHECKOUT ====================

    pub async fn checkout(
        db: &DatabaseConnection,
        payload: &dto_checkout::CheckoutDto,
        cashier_id: i32,
    ) -> Result<dto_checkout::CheckoutDetail, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::checkout_in_transaction(&txn, payload, cashier_id).await;

        match result {
            Ok(data) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(data)
            }
            Err(error) => {
                if let Err(rollback_error) = txn.rollback().await {
                    tracing::error!("Checkout rollback failed: {}", rollback_error);
                }

                Err(error)
            }
        }
    }

    // ==================== CHECKOUT TRANSACTION ====================

    async fn checkout_in_transaction(
        txn: &DatabaseTransaction,
        payload: &dto_checkout::CheckoutDto,
        cashier_id: i32,
    ) -> Result<dto_checkout::CheckoutDetail, String> {
        // 1. Validate cart ID.
        let cart_id = payload
            .cart_id
            .ok_or_else(|| "Cart ID is required".to_string())?;

        // 2. Find the cashier's cart in the requested store.
        //    Kepemilikan cart & order selalu dari token (cashier_id),
        //    bukan dari `user_id` pada body request.
        let cart = carts::Entity::find_by_id(cart_id)
            .filter(carts::Column::StoreId.eq(payload.store_id))
            .filter(carts::Column::UserId.eq(cashier_id))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Cart not found for this store and user".to_string())?;

        // 3. Load cart items.
        let cart_items_data = cart_items::Entity::find()
            .filter(cart_items::Column::CartId.eq(cart.id))
            .filter(cart_items::Column::StoreId.eq(cart.store_id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        if cart_items_data.is_empty() {
            return Err("Cannot checkout an empty cart".to_string());
        }

        let now = Utc::now().fixed_offset();

        let shipping_cost = payload.shipping_cost.unwrap_or(Decimal::ZERO);
        let manual_discount = payload.discount.unwrap_or(Decimal::ZERO);
        let tax_amount = payload.tax_amount.unwrap_or(Decimal::ZERO);
        let service_charge = payload.service_charge.unwrap_or(Decimal::ZERO);

        if shipping_cost < Decimal::ZERO
            || manual_discount < Decimal::ZERO
            || tax_amount < Decimal::ZERO
            || service_charge < Decimal::ZERO
        {
            return Err(
                "Shipping cost, discount, tax and service charge cannot be negative".to_string(),
            );
        }

        // 4. Validate products, calculate subtotal and reduce store stock.
        let mut subtotal = Decimal::ZERO;
        let mut order_items_data: Vec<dto_checkout::OrderItem> = Vec::new();

        for item in &cart_items_data {
            if item.qty <= 0 {
                return Err(format!(
                    "Invalid quantity for product ID {}",
                    item.product_id
                ));
            }

            // 4a. Product master data (centralized, tidak lagi per toko).
            let product = products::Entity::find_by_id(item.product_id)
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Product {} not found", item.product_id))?;

            // 4b. Assignment + store stock, locked until the transaction ends.
            // Hanya assignment aktif yang boleh dijual di toko ini.
            let store_product = store_products::Entity::find()
                .filter(store_products::Column::StoreId.eq(payload.store_id))
                .filter(store_products::Column::ProductId.eq(product.id))
                .filter(store_products::Column::IsActive.eq(true))
                .lock_exclusive()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Product {} is not assigned to this store", product.name))?;
            let available = store_product.stock;

            if available < item.qty {
                return Err(format!(
                    "Insufficient stock for product {}. Available: {}, requested: {}",
                    product.name, available, item.qty
                ));
            }

            // 4c. Harga efektif toko: override toko, fallback harga master.
            // Nilai ini disalin ke order_items sebagai snapshot transaksi.
            let price = store_product
                .selling_price
                .or(product.selling_price)
                .ok_or_else(|| format!("Product {} has no selling price", product.name))?;
            let item_subtotal = price * Decimal::from(item.qty);

            subtotal += item_subtotal;

            // 4d. Decrease store stock inside the same transaction.
            let mut stock_active: store_products::ActiveModel = store_product.into();
            stock_active.stock = ActiveValue::Set(available - item.qty);
            stock_active.updated_at = ActiveValue::Set(Some(now));

            stock_active.update(txn).await.map_err(|e| e.to_string())?;

            // 4e. Keep a snapshot of name and price for the insert step.
            order_items_data.push(dto_checkout::OrderItem {
                id: 0,
                order_id: 0,
                product_id: product.id,
                product_name: product.name,
                price: Some(price),
                qty: item.qty,
                subtotal: Some(item_subtotal),
                discount_amount: None,
                discount_id: None,
                discount_name: None,
                created_at: Some(now),
                updated_at: Some(now),
            });
        }

        // 4f. Resolve discount rules. Diskon dari aturan toko dihitung di server
        // agar tidak bisa dimanipulasi dari klien dan tetap terikat ke toko ini.
        // Diskon PRODUCT/GROUP dipotong per baris; diskon ORDER dipotong dari
        // total. Keduanya dikumpulkan ke `discount` (total potongan) agar
        // total transaksi tetap konsisten.
        let mut line_discounts: HashMap<i32, (Decimal, i32, String)> = HashMap::new();

        let (mut discount, discount_id, discount_name) =
            if let Some(discount_id) = payload.discount_id {
                let rule = discounts::Entity::find_by_id(discount_id)
                    .filter(discounts::Column::StoreId.eq(payload.store_id))
                    .one(txn)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "Discount not found for this store".to_string())?;

                if !rule.is_active {
                    return Err("Discount is not active".to_string());
                }

                if let Some(start) = rule.start_date {
                    if now < start {
                        return Err("Discount is not available yet".to_string());
                    }
                }

                if let Some(end) = rule.end_date {
                    if now > end {
                        return Err("Discount has expired".to_string());
                    }
                }

                if subtotal < rule.min_purchase {
                    return Err(format!(
                        "Minimum purchase for this discount is {}",
                        rule.min_purchase
                    ));
                }

                if rule.scope == "PRODUCT" || rule.scope == "GROUP" {
                    // Potongan per produk yang ditunjuk. Maksimal sebesar subtotal
                    // produk-produk tersebut; baris lain tidak terpengaruh.
                    let targets = DiscountRepository::resolve_target_products(txn, &rule).await?;

                    let mut product_amount = Decimal::ZERO;
                    for item in &order_items_data {
                        if targets.contains(&item.product_id) {
                            let line_amount = item.subtotal.unwrap_or(Decimal::ZERO);
                            let amount = DiscountRepository::per_product_amount(&rule, line_amount);
                            if amount > Decimal::ZERO {
                                product_amount += amount;
                                line_discounts
                                    .insert(item.product_id, (amount, rule.id, rule.name.clone()));
                            }
                        }
                    }

                    let amount = product_amount.round_dp(0).min(subtotal);
                    (amount, Some(rule.id), Some(rule.name))
                } else {
                    let amount = match rule.discount_type.to_uppercase().as_str() {
                        "PERCENTAGE" | "PERCENT" => {
                            let mut amount = subtotal * rule.value / Decimal::from(100);
                            if let Some(cap) = rule.max_discount {
                                if cap > Decimal::ZERO && amount > cap {
                                    amount = cap;
                                }
                            }
                            amount
                        }
                        "FIXED" | "NOMINAL" => rule.value.min(subtotal),
                        other => {
                            return Err(format!("Unknown discount type: {}", other));
                        }
                    };

                    // Nominal order disimpan dalam rupiah bulat.
                    let amount = amount.round_dp(0).min(subtotal);
                    (amount, Some(rule.id), Some(rule.name))
                }
            } else {
                (manual_discount, None, None)
            };

        // Manual order-discount tidak boleh melebihi subtotal (diskon produk
        // sudah dijamin tidak melebihi barisnya masing-masing).
        if discount > subtotal {
            discount = subtotal;
        }

        // 4g. Member (tier) discount. Diskon member dihitung setelah diskon toko
        // dan tidak boleh membuat total menjadi negatif.
        let mut membership_tier_name: Option<String> = None;
        let mut member_discount = Decimal::ZERO;
        let mut customer_id: Option<i32> = None;
        let mut customer_model: Option<customers::Model> = None;
        // Salinan pelanggan untuk pembuatan hutang setelah point diproses.
        let mut checkout_customer: Option<customers::Model> = None;
        let mut is_member = false;
        let mut current_points = Decimal::ZERO;
        let mut current_tier_min = Decimal::ZERO;
        let mut member_owner_id: Option<i32> = None;
        let mut store_owner_id: Option<i32> = None;

        if let Some(cid) = payload.customer_id {
            // Member berlaku lintas toko milik owner yang sama.
            let store_owner = stores::Entity::find_by_id(payload.store_id)
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .map(|s| s.owner_id)
                .ok_or_else(|| "Store not found".to_string())?;
            store_owner_id = Some(store_owner);

            // Pelanggan mengikuti toko transaksi. `owner_id` pelanggan hanya
            // terisi untuk member, jadi tidak boleh dijadikan syarat di sini
            // (pelanggan non-member harus tetap bisa dipakai checkout).
            let customer = customers::Entity::find_by_id(cid)
                .filter(customers::Column::StoreId.eq(payload.store_id))
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Customer not found for this store".to_string())?;

            customer_id = Some(customer.id);
            is_member = customer.is_member;
            current_points = customer.points.unwrap_or(Decimal::ZERO);
            member_owner_id = customer.owner_id;

            if customer.is_member {
                let tier = match customer.membership_tier_id {
                    Some(tier_id) => find_owner_tier(txn, store_owner, tier_id)
                        .await
                        .map_err(|e| e.to_string())?,
                    None => resolve_owner_tier_by_points(txn, store_owner, current_points)
                        .await
                        .map_err(|e| e.to_string())?,
                };

                if let Some(tier) = tier {
                    let max_member = std::cmp::max(subtotal - discount, Decimal::ZERO);
                    let mut amount =
                        (subtotal * tier.discount_percent / Decimal::from(100)).round_dp(0);
                    if amount > max_member {
                        amount = max_member;
                    }

                    member_discount = amount;
                    membership_tier_name = Some(tier.name.clone());
                    current_tier_min = tier.min_points;
                }
            }

            customer_model = Some(customer.clone());
            checkout_customer = Some(customer);
        }

        let subtotal_before_redeem =
            subtotal + shipping_cost + tax_amount + service_charge - discount - member_discount;

        if subtotal_before_redeem < Decimal::ZERO {
            return Err("Discount cannot exceed the order amount".to_string());
        }

        // 4h. Redeem point (member aktif & loyalty aktif saja). Backend
        // memvalidasi saldo dan minimum redeem; nilai point tidak boleh
        // melebihi saldo atau menghasilkan total negatif.
        let settings = if let Some(owner_id) = member_owner_id {
            Some(
                LoyaltyRepository::ensure_settings(txn, owner_id)
                    .await
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };

        let loyalty_active = matches!(&settings, Some(s) if s.loyalty_enabled);
        let member_active = customer_model
            .as_ref()
            .is_some_and(|c| c.is_active.eq_ignore_ascii_case("true"));
        let can_use_points = is_member && member_active && loyalty_active;

        let mut points_redeemed = Decimal::ZERO;
        let mut redeem_discount = Decimal::ZERO;

        if can_use_points {
            if let (Some(settings), Some(_owner_id)) = (&settings, member_owner_id) {
                let requested = if payload.use_all_points.unwrap_or(false) {
                    Some(current_points)
                } else {
                    payload.points_to_redeem
                };

                if let Some(raw) = requested {
                    let requested = raw.round_dp(0);

                    if requested < Decimal::ZERO {
                        return Err("Points to redeem cannot be negative".to_string());
                    }

                    if requested > Decimal::ZERO {
                        if requested < settings.min_redeem {
                            return Err(format!(
                                "Minimum redeem is {} points",
                                settings.min_redeem
                            ));
                        }

                        if requested > current_points {
                            return Err(format!(
                                "Not enough points: balance is {}, requested {}",
                                current_points, requested
                            ));
                        }

                        // Potongan rupiah dibatasi agar total tidak negatif.
                        let max_discount = subtotal_before_redeem;
                        let requested_discount = (requested * settings.redeem_value).round_dp(0);

                        if settings.redeem_value <= Decimal::ZERO {
                            return Err("Point conversion is not configured".to_string());
                        }

                        let (points_used, discount_value) = if requested_discount > max_discount {
                            let affordable = (max_discount / settings.redeem_value)
                                .floor()
                                .min(requested);
                            (affordable, (affordable * settings.redeem_value).round_dp(0))
                        } else {
                            (requested, requested_discount)
                        };

                        if points_used < settings.min_redeem && points_used < requested {
                            return Err(format!(
                                "Order amount only allows using {} points (minimum {})",
                                points_used, settings.min_redeem
                            ));
                        }

                        points_redeemed = points_used;
                        redeem_discount = discount_value;
                    }
                }
            }
        } else if payload.points_to_redeem.is_some_and(|p| p > Decimal::ZERO)
            || payload.use_all_points.unwrap_or(false)
        {
            return Err(
                "Points can only be used by an active member of an active loyalty program"
                    .to_string(),
            );
        }

        let total = subtotal_before_redeem - redeem_discount;

        if total < Decimal::ZERO {
            return Err("Discount cannot exceed the order amount".to_string());
        }
        // 5. Determine payment state.
        // Mode hutang/kasbon: `paid_amount` diperlakukan sebagai DP, bukan
        // pelunasan. Sisa tagihan disimpan sebagai hutang pelanggan.
        let is_debt = payload.create_debt.unwrap_or(false)
            || payload.payment_method_id.eq_ignore_ascii_case("DEBT");
        let is_cash = !is_debt && payload.payment_method_id.eq_ignore_ascii_case("CASH");
        let paid_amount = payload.paid_amount.unwrap_or(Decimal::ZERO);
        // Metode tersimpan selalu DEBT untuk transaksi kasbon agar laporan bisa
        // membedakannya dari pembayaran tunai/non-tunai biasa.
        let payment_method_id = if is_debt {
            "DEBT".to_string()
        } else {
            payload.payment_method_id.trim().to_uppercase()
        };

        if paid_amount < Decimal::ZERO {
            return Err("Paid amount cannot be negative".to_string());
        }

        if is_debt {
            if customer_id.is_none() || checkout_customer.is_none() {
                return Err("Customer is required for debt checkout".to_string());
            }
            if paid_amount > total {
                return Err("Initial payment cannot exceed the order total".to_string());
            }
            if payload
                .debt_installment_count
                .is_some_and(|count| count < 1)
            {
                return Err("Installment count must be at least 1".to_string());
            }
            if payload
                .debt_installment_amount
                .is_some_and(|amount| amount <= Decimal::ZERO)
            {
                return Err("Installment amount must be greater than 0".to_string());
            }
        } else if is_cash && paid_amount < total {
            return Err("Insufficient cash payment".to_string());
        }
        let payment_status = if paid_amount >= total {
            "PAID"
        } else {
            "PENDING"
        };
        let order_status = if payment_status == "PAID" {
            "COMPLETED"
        } else {
            "PENDING"
        };

        let change_amount = if is_cash && paid_amount > total {
            paid_amount - total
        } else {
            Decimal::ZERO
        };

        // 5c. Point earned dihitung setelah redeem, sesuai pengaturan owner.
        // Rumus lama (1 poin / Rp1.000) diganti agar rasio diatur owner.
        let points_earned = if is_member && member_active && loyalty_active {
            match &settings {
                Some(settings) if settings.earn_rate > Decimal::ZERO => {
                    (total / settings.earn_rate).floor()
                }
                _ => Decimal::ZERO,
            }
        } else {
            Decimal::ZERO
        };

        // 6. Generate order number.
        let order_number = format!("ORD-{}", Utc::now().timestamp_micros());

        // 7. Insert order. `user_id` order = kasir dari token.
        let order_number_value = order_number.clone();
        let order_active = orders::ActiveModel {
            user_id: ActiveValue::Set(cashier_id),
            store_id: ActiveValue::Set(payload.store_id),
            order_number: ActiveValue::Set(order_number),
            status: ActiveValue::Set(order_status.to_string()),
            subtotal: ActiveValue::Set(Some(subtotal)),
            shipping_cost: ActiveValue::Set(Some(shipping_cost)),
            discount: ActiveValue::Set(Some(discount)),
            discount_id: ActiveValue::Set(discount_id),
            discount_name: ActiveValue::Set(discount_name),
            customer_id: ActiveValue::Set(customer_id),
            member_discount: ActiveValue::Set(if is_member {
                Some(member_discount)
            } else {
                None
            }),
            membership_tier_name: ActiveValue::Set(membership_tier_name),
            points_earned: ActiveValue::Set(customer_id.map(|_| points_earned)),
            points_redeemed: ActiveValue::Set(if points_redeemed > Decimal::ZERO {
                Some(points_redeemed)
            } else {
                None
            }),
            redeem_discount: ActiveValue::Set(if redeem_discount > Decimal::ZERO {
                Some(redeem_discount)
            } else {
                None
            }),
            tax_amount: ActiveValue::Set(Some(tax_amount)),
            service_charge: ActiveValue::Set(Some(service_charge)),
            total: ActiveValue::Set(Some(total)),
            shipping_name: ActiveValue::Set(payload.shipping_name.trim().to_string()),
            shipping_phone: ActiveValue::Set(payload.shipping_phone.trim().to_string()),
            shipping_address: ActiveValue::Set(payload.shipping_address.trim().to_string()),
            payment_method_id: ActiveValue::Set(payment_method_id.clone()),
            payment_status: ActiveValue::Set(payment_status.to_string()),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        };

        let order = order_active.insert(txn).await.map_err(|e| e.to_string())?;

        // 7b. Buku besar point: REDEEM lalu EARN. Keduanya dalam transaksi yang
        // sama dengan order; unique index (order_id, transaction_type) mencegah
        // point tercatat dua kali bila checkout diproses ulang.
        let mut points_balance_after: Option<Decimal> = None;

        if let (Some(member_id), Some(owner_id)) = (customer_id, member_owner_id) {
            let order_ref = Some(order.id);
            let order_number_ref = Some(order_number_value.as_str());
            let expires_at = settings
                .as_ref()
                .and_then(|s| LoyaltyRepository::expiry_for(s, now));

            if points_redeemed > Decimal::ZERO {
                let outcome = LoyaltyRepository::record(
                    txn,
                    LedgerEntry {
                        owner_id,
                        customer_id: member_id,
                        store_id: Some(payload.store_id),
                        transaction_type: POINT_TYPE_REDEEM,
                        direction: LedgerDirection::Debit,
                        points: points_redeemed,
                        reference_type: Some(dto_loyalty::REFERENCE_ORDER),
                        reference_id: order_ref,
                        order_id: order_ref,
                        order_number: order_number_ref,
                        description: Some(format!(
                            "Redeem {} points for order {}",
                            points_redeemed, order_number_value
                        )),
                        created_by: Some(cashier_id),
                        expires_at: None,
                    },
                )
                .await?;
                points_balance_after = Some(outcome.balance_after);
            }

            if points_earned > Decimal::ZERO {
                let outcome = LoyaltyRepository::record(
                    txn,
                    LedgerEntry {
                        owner_id,
                        customer_id: member_id,
                        store_id: Some(payload.store_id),
                        transaction_type: POINT_TYPE_EARN,
                        direction: LedgerDirection::Credit,
                        points: points_earned,
                        reference_type: Some(dto_loyalty::REFERENCE_ORDER),
                        reference_id: order_ref,
                        order_id: order_ref,
                        order_number: order_number_ref,
                        description: Some(format!(
                            "Earn {} points from order {}",
                            points_earned, order_number_value
                        )),
                        created_by: Some(cashier_id),
                        expires_at,
                    },
                )
                .await?;
                points_balance_after = Some(outcome.balance_after);
            }

            // Naikkan tier otomatis bila point sudah mencapai tier lebih tinggi
            // dalam lingkup owner yang sama.
            if points_earned > Decimal::ZERO {
                if let Some(model) = customer_model.take() {
                    let balance = points_balance_after.unwrap_or(current_points);
                    if let Some(tier) = resolve_owner_tier_by_points(txn, owner_id, balance)
                        .await
                        .map_err(|e| e.to_string())?
                    {
                        if tier.min_points >= current_tier_min
                            && model.membership_tier_id != Some(tier.id)
                        {
                            let mut active: customers::ActiveModel = model.into();
                            active.membership_tier_id = ActiveValue::Set(Some(tier.id));
                            active.updated_at = ActiveValue::Set(Some(now));
                            active.update(txn).await.map_err(|e| e.to_string())?;
                        }
                    }
                }
            }
        }

        // 8. Insert order items with the generated order ID.
        let mut saved_items = Vec::new();

        for item in order_items_data {
            let (line_discount, line_discount_id, line_discount_name) =
                match line_discounts.get(&item.product_id) {
                    Some((amount, id, name)) => (Some(*amount), Some(*id), Some(name.clone())),
                    None => (None, None, None),
                };

            let item_active = order_items::ActiveModel {
                order_id: ActiveValue::Set(order.id),
                product_id: ActiveValue::Set(item.product_id),
                product_name: ActiveValue::Set(item.product_name),
                price: ActiveValue::Set(item.price),
                qty: ActiveValue::Set(item.qty),
                subtotal: ActiveValue::Set(item.subtotal),
                discount_amount: ActiveValue::Set(line_discount),
                discount_id: ActiveValue::Set(line_discount_id),
                discount_name: ActiveValue::Set(line_discount_name),
                created_at: ActiveValue::Set(Some(now)),
                updated_at: ActiveValue::Set(Some(now)),
                ..Default::default()
            };

            let saved = item_active.insert(txn).await.map_err(|e| e.to_string())?;

            saved_items.push(dto_checkout::OrderItem {
                id: saved.id,
                order_id: saved.order_id,
                product_id: saved.product_id,
                product_name: saved.product_name,
                price: saved.price,
                qty: saved.qty,
                subtotal: saved.subtotal,
                discount_amount: saved.discount_amount,
                discount_id: saved.discount_id,
                discount_name: saved.discount_name,
                created_at: saved.created_at,
                updated_at: saved.updated_at,
            });
        }

        // 9. Insert payment.
        let payment_active = payments::ActiveModel {
            order_id: ActiveValue::Set(order.id),
            payment_method_id: ActiveValue::Set(payment_method_id.clone()),
            amount: ActiveValue::Set(Some(total)),
            paid_amount: ActiveValue::Set(Some(paid_amount)),
            change_amount: ActiveValue::Set(Some(change_amount)),
            reference_number: ActiveValue::Set(String::new()),
            status: ActiveValue::Set(payment_status.to_string()),
            paid_at: ActiveValue::Set(if payment_status == "PAID" {
                Some(now)
            } else {
                None
            }),
            created_by: ActiveValue::Set(cashier_id),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        };

        let payment = payment_active
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?;

        // 9b. Catat penjualan tunai ke sesi kas kasir pada transaksi yang sama.
        // Checkout tunai wajib memiliki sesi kas terbuka agar uang yang masuk
        // ke laci selalu tercatat di laporan kas.
        if is_cash && total > Decimal::ZERO {
            CashRepository::record_cash_sale(txn, payload.store_id, cashier_id, order.id, total)
                .await?;
        }

        // 9c. Mode hutang/kasbon: DP tunai (bila ada) ikut masuk ke sesi kas,
        // lalu header hutang + pembayaran awal disimpan di transaksi yang sama.
        if is_debt && paid_amount > Decimal::ZERO {
            CashRepository::record_cash_sale(
                txn,
                payload.store_id,
                cashier_id,
                order.id,
                paid_amount,
            )
            .await?;
        }

        let debt = if is_debt {
            let debt_customer = checkout_customer
                .as_ref()
                .ok_or_else(|| "Customer is required for debt checkout".to_string())?;
            let owner_id = store_owner_id.ok_or_else(|| "Store owner not found".to_string())?;
            let note = payload
                .debt_note
                .as_ref()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .or_else(|| Some(format!("Kasbon dari pesanan {}", order_number_value)));

            let debt_payload = dto_debt::CreateDebtDto {
                store_id: payload.store_id,
                customer_id: debt_customer.id,
                order_id: Some(order.id),
                principal_amount: total,
                due_date: payload.debt_due_date,
                installment_count: payload.debt_installment_count,
                installment_amount: payload.debt_installment_amount,
                note,
                initial_payment: if paid_amount > Decimal::ZERO {
                    Some(paid_amount)
                } else {
                    None
                },
                payment_method_id: Some("CASH".to_string()),
            };

            Some(
                DebtRepository::create_debt_in_txn(
                    txn,
                    &debt_payload,
                    debt_customer,
                    Some(owner_id),
                    cashier_id,
                )
                .await?,
            )
        } else {
            None
        };

        // 10. Clear cart items after successful checkout processing.
        cart_items::Entity::delete_many()
            .filter(cart_items::Column::CartId.eq(cart.id))
            .filter(cart_items::Column::StoreId.eq(cart.store_id))
            .exec(txn)
            .await
            .map_err(|e| e.to_string())?;

        carts::Entity::delete_by_id(cart.id)
            .exec(txn)
            .await
            .map_err(|e| e.to_string())?;

        // 11. Build response. The caller commits after this returns.
        Ok(dto_checkout::CheckoutDetail {
            order: Self::order_to_dto(order, points_balance_after),
            items: saved_items,
            payment: Some(Self::payment_to_dto(payment)),
            debt,
        })
    }

    // ==================== HELPER: ORDER -> DTO ====================

    fn order_to_dto(
        order: orders::Model,
        points_balance_after: Option<Decimal>,
    ) -> dto_checkout::Order {
        dto_checkout::Order {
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
            points_redeemed: order.points_redeemed,
            redeem_discount: order.redeem_discount,
            points_balance: points_balance_after,
            tax_amount: order.tax_amount,
            service_charge: order.service_charge,
            total: order.total,
            shipping_name: order.shipping_name,
            shipping_phone: order.shipping_phone,
            shipping_address: order.shipping_address,
            payment_method_id: order.payment_method_id,
            payment_status: order.payment_status,
            created_at: order.created_at,
            updated_at: order.updated_at,
        }
    }

    // ==================== HELPER: PAYMENT -> DTO ====================

    fn payment_to_dto(payment: payments::Model) -> dto_checkout::Payment {
        dto_checkout::Payment {
            id: payment.id,
            order_id: payment.order_id,
            payment_method_id: payment.payment_method_id,
            amount: payment.amount,
            paid_amount: payment.paid_amount,
            change_amount: payment.change_amount,
            reference_number: payment.reference_number,
            status: payment.status,
            paid_at: payment.paid_at,
            created_by: payment.created_by,
            created_at: payment.created_at,
            updated_at: payment.updated_at,
        }
    }
}
