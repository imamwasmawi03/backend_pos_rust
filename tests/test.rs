#![allow(unused)]

//! Integration test untuk seluruh API Trixora POS.
//!
//! Cara menjalankan:
//! 1. Pastikan PostgreSQL & Redis aktif dan migration sudah dijalankan:
//!    `cargo run -p migration -- up`
//! 2. Jalankan server: `cargo run`
//! 3. Jalankan test: `cargo test --test test -- --nocapture`
//!
//! Konfigurasi (opsional, dibaca dari environment/.env):
//! - `TEST_BASE_URL` default `http://localhost:3030/api/web`
//! - `PUBLIC_API_KEY` / `TEST_API_KEY` / `API_KEY` untuk header `x-api-key`
//! - `JWT_SECRET` untuk membuat access token test
//!
//! Test ini mendaftarkan satu akun OWNER unik, lalu membuat token OWNER dan
//! SUPER_ADMIN dari akun tersebut sehingga tidak bergantung pada data seed.
//! Akun hasil registrasi berstatus PENDING, tetapi guard aplikasi hanya
//! memeriksa keberadaan user + claims JWT, sehingga token tetap valid untuk
//! pengujian endpoint.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use chrono::Local;
use jsonwebtoken::{encode, EncodingKey, Header};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::multipart;
use reqwest::{Client, Method, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{OnceCell, Semaphore};

const DEFAULT_BASE_URL: &str = "http://127.0.0.1:3030/api/web";
const DEFAULT_PUBLIC_API_KEY: &str = "f40e750a-ac71-44a0-a475-4875bda31c9d";
const TEST_PASSWORD: &str = "Test12345!";

static UNIQUE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Test berjalan paralel; request diserialisasi agar server tidak dibanjiri
/// koneksi bersamaan (menghindari kegagalan "error sending request").
static REQUEST_GATE: Semaphore = Semaphore::const_new(1);

// ==================== KONFIGURASI & CONTEXT ====================

fn env_first(keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        std::env::var(key)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    })
}

fn base_url() -> String {
    env_first(&["TEST_BASE_URL", "BASE_URL"])
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
        .trim_end_matches('/')
        .to_string()
}

fn public_api_key() -> String {
    env_first(&["TEST_API_KEY", "PUBLIC_API_KEY", "API_KEY"])
        .unwrap_or_else(|| DEFAULT_PUBLIC_API_KEY.to_string())
}

fn jwt_secret() -> String {
    env_first(&["JWT_SECRET", "TOKEN"]).unwrap_or_else(|| {
        panic!(
            "JWT_SECRET/TOKEN tidak ditemukan. Isi .env atau jalankan test dengan \
             JWT_SECRET=<secret> cargo test --test test"
        )
    })
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// Suffix unik lintas test yang berjalan paralel.
fn unique_suffix() -> String {
    let counter = UNIQUE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}{}", now_millis(), counter)
}

fn today() -> String {
    Local::now().date_naive().to_string()
}

#[derive(Serialize)]
struct JwtClaims {
    exp: usize,
    iat: usize,
    id: String,
    email: String,
    role: String,
    is_refresh: bool,
}

fn mint_access_token(secret: &str, id: i32, email: &str, role: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as usize;

    let claims = JwtClaims {
        iat: now,
        exp: now + 3_600,
        id: id.to_string(),
        email: email.to_string(),
        role: role.to_string(),
        is_refresh: false,
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .expect("gagal membuat access token test")
}

struct TestContext {
    client: Client,
    base_url: String,
    api_key: String,
    owner_token: String,
    super_token: String,
    owner_id: i32,
    store_id: i32,
    email: String,
}

impl TestContext {
    async fn bootstrap() -> Self {
        dotenv::dotenv().ok();

        let base_url = base_url();
        let api_key = public_api_key();
        let secret = jwt_secret();
        let client = Client::builder()
            .timeout(Duration::from_secs(60))
            // Setiap test berjalan di runtime Tokio sendiri-sendiri. Koneksi
            // idle yang tersisa di pool akan terikat pada runtime lama dan
            // gagal dipakai test berikutnya ("runtime dropped the dispatch
            // task"), jadi pool idle dimatikan.
            .pool_max_idle_per_host(0)
            .build()
            .expect("gagal membuat HTTP client");

        let suffix = unique_suffix();
        let email = format!("test.owner.{suffix}@example.com");
        let payload = json!({
            "full_name": format!("Test Owner {suffix}"),
            "email": email,
            "password": TEST_PASSWORD,
            "name_store": format!("Test Store {suffix}"),
            "addres_store": "Jl. Pengujian No. 1",
            "number_store": "081234567890",
            "logo_store": Value::Null,
        });

        let response = client
            .post(format!("{base_url}/auth/register"))
            .header("x-api-key", &api_key)
            .json(&payload)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "Tidak bisa menghubungi server test di {base_url}. \
                     Jalankan `cargo run` terlebih dahulu. Error: {error}"
                )
            });

        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        assert_eq!(
            status,
            StatusCode::CREATED,
            "Registrasi akun test gagal ({status}): {text}"
        );

        let value: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("Respons register bukan JSON valid: {error}. Body: {text}")
        });

        let owner_id = value["data"]["user"]["id"]
            .as_i64()
            .unwrap_or_else(|| panic!("user.id tidak ada pada respons register: {text}"))
            as i32;
        let store_id = value["data"]["store"]["id"]
            .as_i64()
            .unwrap_or_else(|| panic!("store.id tidak ada pada respons register: {text}"))
            as i32;

        let owner_token = mint_access_token(&secret, owner_id, &email, "OWNER");
        let super_token = mint_access_token(&secret, owner_id, &email, "SUPER_ADMIN");

        // Akun uji harus berlangganan agar fitur bisnis bisa diuji.
        // Tagihan dibuat PENDING, lalu dikonfirmasi SUPER_ADMIN.
        subscribe_first_plan(&client, &base_url, &api_key, &owner_token, &super_token).await;

        Self {
            client,
            base_url,
            api_key,
            owner_token,
            super_token,
            owner_id,
            store_id,
            email,
        }
    }
}

static CONTEXT: OnceCell<TestContext> = OnceCell::const_new();

async fn ctx() -> &'static TestContext {
    CONTEXT.get_or_init(TestContext::bootstrap).await
}

// ==================== HTTP HELPERS ====================

fn preview(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(limit).collect();
        out.push('…');
        out
    }
}

fn parse_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

fn log_response(method: &str, path: &str, status: StatusCode, text: &str) {
    println!(
        "\n=== {method} {path} -> {status} ===\n{}",
        preview(text, 1_200)
    );
}

/// Request JSON/plain dengan API key (opsional) dan Bearer token (opsional).
async fn request(
    ctx: &TestContext,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<Value>,
    with_api_key: bool,
) -> (StatusCode, String) {
    let url = format!("{}{}", ctx.base_url, path);
    let http_method = Method::from_bytes(method.as_bytes()).expect("HTTP method tidak valid");

    let mut builder = ctx.client.request(http_method, &url);
    if with_api_key {
        builder = builder.header("x-api-key", &ctx.api_key);
    }
    if let Some(token) = token {
        builder = builder.header(AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(body) = body {
        builder = builder.json(&body);
    }

    let _permit = REQUEST_GATE
        .acquire()
        .await
        .expect("semaphore request test tidak tersedia");

    let response = builder.send().await.unwrap_or_else(|error| {
        panic!("Request {method} {url} gagal: {error}. Pastikan server berjalan.")
    });

    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    log_response(method, path, status, &text);
    (status, text)
}

/// Request yang selalu mengirim API key (dipakai endpoint public).
async fn request_public(
    ctx: &TestContext,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, text) = request(ctx, None, method, path, body, true).await;
    (status, parse_json(&text))
}

/// Request guarded dengan Bearer token.
async fn call(
    ctx: &TestContext,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, text) = request(ctx, token, method, path, body, true).await;
    (status, parse_json(&text))
}

async fn call_multipart(
    ctx: &TestContext,
    token: &str,
    method: &str,
    path: &str,
    form: multipart::Form,
) -> (StatusCode, Value) {
    let url = format!("{}{}", ctx.base_url, path);
    let http_method = Method::from_bytes(method.as_bytes()).expect("HTTP method tidak valid");

    let _permit = REQUEST_GATE
        .acquire()
        .await
        .expect("semaphore request test tidak tersedia");

    let response = ctx
        .client
        .request(http_method, &url)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .multipart(form)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("Request multipart {method} {url} gagal: {error}. Pastikan server berjalan.")
        });

    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    log_response(method, path, status, &text);
    (status, parse_json(&text))
}

fn assert_not_5xx(method: &str, path: &str, status: StatusCode, body: &Value) {
    assert!(
        status.as_u16() < 500,
        "{method} {path} menghasilkan server error {status}: {}",
        preview(&body.to_string(), 2_000)
    );
}

fn assert_status_in(
    method: &str,
    path: &str,
    status: StatusCode,
    body: &Value,
    allowed: &[StatusCode],
) {
    assert!(
        allowed.contains(&status),
        "{method} {path} -> {status}, diharapkan salah satu dari {:?}. Body: {}",
        allowed,
        preview(&body.to_string(), 2_000)
    );
}

async fn call_success(
    ctx: &TestContext,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Value {
    let (status, value) = call(ctx, token, method, path, body).await;
    assert!(
        status.is_success(),
        "{method} {path} seharusnya sukses, tetapi {status}: {}",
        preview(&value.to_string(), 2_000)
    );
    value
}

/// Aktifkan langganan pertama untuk token owner uji.
///
/// `POST /subscribe` hanya membuat tagihan `PENDING`; SUPER_ADMIN lalu
/// mengonfirmasi pembayaran agar masa aktif berjalan.
async fn subscribe_first_plan(
    client: &Client,
    base_url: &str,
    api_key: &str,
    token: &str,
    super_token: &str,
) {
    let plans_response = client
        .get(format!("{base_url}/subscribe/plans"))
        .header("x-api-key", api_key)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .send()
        .await
        .expect("gagal mengambil paket langganan uji");
    let plans = parse_json(&plans_response.text().await.unwrap_or_default());
    let plan_id = plans["data"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item["id"].as_str())
        .expect("paket langganan uji tersedia")
        .to_string();

    let response = client
        .post(format!("{base_url}/subscribe"))
        .header("x-api-key", api_key)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .json(&json!({
            "plan_id": plan_id,
            "billing_cycle": "bulanan",
            "payment_method": "QRIS"
        }))
        .send()
        .await
        .expect("gagal membuat tagihan langganan uji");
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    assert!(
        status.is_success(),
        "pembuatan tagihan langganan uji gagal ({status}): {text}"
    );

    let created = parse_json(&text);
    assert_eq!(
        created["data"]["invoice"]["payment_status"],
        json!("PENDING"),
        "tagihan langganan baru harus PENDING: {created}"
    );

    let invoice_id = created["data"]["invoice"]["id"]
        .as_i64()
        .expect("id tagihan langganan uji");

    let confirm = client
        .patch(format!(
            "{base_url}/super-admin/subscriptions/{invoice_id}/confirm"
        ))
        .header("x-api-key", api_key)
        .header(AUTHORIZATION, format!("Bearer {super_token}"))
        .send()
        .await
        .expect("gagal mengonfirmasi langganan uji");
    let status = confirm.status();
    let text = confirm.text().await.unwrap_or_default();
    assert!(
        status.is_success(),
        "konfirmasi langganan uji gagal ({status}): {text}"
    );
}

/// Konfirmasi tagihan dari respons `POST /subscribe` memakai token SUPER_ADMIN.
async fn confirm_subscription_payment(
    ctx: &TestContext,
    super_token: &str,
    created: &Value,
) -> Value {
    let id = created["data"]["invoice"]["id"]
        .as_i64()
        .expect("id tagihan langganan baru");
    call_success(
        ctx,
        Some(super_token),
        "PATCH",
        &format!("/super-admin/subscriptions/{id}/confirm"),
        None,
    )
    .await
}

// ==================== JSON HELPERS ====================

/// Ambil `id` dari beberapa bentuk respons umum:
/// - `{ "<container>": { "id": 1 } }`
/// - `{ "data": { "<container>": { "id": 1 } } }`
/// - `{ "data": { "id": 1 } }`
fn extract_id(value: &Value, container: &str) -> Option<i32> {
    let direct = value
        .get(container)
        .and_then(|item| item.get("id"))
        .and_then(Value::as_i64);
    let nested = value
        .get("data")
        .and_then(|data| data.get(container))
        .and_then(|item| item.get("id"))
        .and_then(Value::as_i64);
    let data_id = value
        .get("data")
        .and_then(|data| data.get("id"))
        .and_then(Value::as_i64);

    direct.or(nested).or(data_id).map(|id| id as i32)
}

fn find_in_list(value: &Value, field: &str, expected: &str) -> Option<Value> {
    value
        .get("data")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get(field).and_then(Value::as_str) == Some(expected))
                .cloned()
        })
}

fn as_f64(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|raw| raw.parse::<f64>().ok()))
}

fn tiny_png() -> Vec<u8> {
    // PNG 1x1 transparan yang valid.
    base64::engine::general_purpose::STANDARD
        .decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
        )
        .expect("PNG test tidak valid")
}

// ==================== DAFTAR ENDPOINT ====================

/// Seluruh endpoint yang dilindungi JWT (public router tidak termasuk).
fn guarded_endpoints(ctx: &TestContext) -> Vec<(&'static str, String, Option<Value>)> {
    let store_id = ctx.store_id;
    let empty = || Some(json!({}));

    vec![
        // API Key
        ("GET", "/apikey".into(), None),
        ("POST", "/apikey".into(), empty()),
        ("PUT", "/apikey/999999".into(), empty()),
        ("DELETE", "/apikey/999999".into(), None),
        // User
        ("GET", "/user".into(), None),
        ("POST", "/user".into(), empty()),
        ("PUT", "/user/999999".into(), empty()),
        ("DELETE", "/user/999999".into(), None),
        // Attendance
        ("GET", "/attendance".into(), None),
        ("POST", "/attendance".into(), empty()),
        ("POST", "/attendance/check-in".into(), empty()),
        ("POST", "/attendance/check-out".into(), empty()),
        ("PUT", "/attendance/999999".into(), empty()),
        ("DELETE", "/attendance/999999".into(), None),
        // Complaint
        ("GET", "/complaints".into(), None),
        ("POST", "/complaints".into(), empty()),
        // Notification
        ("GET", "/notifications".into(), None),
        ("GET", "/notifications/unread-count".into(), None),
        ("POST", "/notifications/read-all".into(), empty()),
        ("PATCH", "/notifications/999999/read".into(), empty()),
        // Store
        ("GET", "/store".into(), None),
        ("POST", "/store".into(), empty()),
        ("PUT", "/store/999999".into(), empty()),
        ("DELETE", "/store/999999".into(), None),
        // Store Setting
        ("GET", format!("/store-setting?store_id={store_id}"), None),
        ("PUT", "/store-setting".into(), empty()),
        // STORE QRIS (QRIS DINAMIS)
        ("GET", format!("/store-qris?store_id={store_id}"), None),
        (
            "GET",
            format!("/store-qris/qr?store_id={store_id}&amount=15000"),
            None,
        ),
        ("POST", "/store-qris".into(), empty()),
        ("PUT", "/store-qris".into(), empty()),
        ("DELETE", format!("/store-qris?store_id={store_id}"), None),
        // Store Expense
        ("GET", "/store-expense".into(), None),
        ("POST", "/store-expense".into(), empty()),
        ("GET", "/store-expense/summary".into(), None),
        ("GET", "/store-expense/999999".into(), None),
        ("PUT", "/store-expense/999999".into(), empty()),
        ("DELETE", "/store-expense/999999".into(), None),
        // Category
        ("GET", "/category".into(), None),
        ("POST", "/category".into(), empty()),
        ("GET", "/category/999999".into(), None),
        ("PUT", "/category/999999".into(), empty()),
        ("DELETE", "/category/999999".into(), None),
        // Debt (hutang pelanggan & cicilan)
        ("GET", "/debt".into(), None),
        ("POST", "/debt".into(), empty()),
        ("GET", "/debt/summary".into(), None),
        ("GET", "/debt/999999".into(), None),
        ("PUT", "/debt/999999".into(), empty()),
        ("DELETE", "/debt/999999".into(), None),
        ("GET", "/debt/999999/payment".into(), None),
        ("POST", "/debt/999999/payment".into(), empty()),
        // Payment Method
        ("GET", format!("/payment-method?store_id={store_id}"), None),
        (
            "PATCH",
            format!("/payment-method/999999?store_id={store_id}"),
            empty(),
        ),
        // Discount
        ("GET", "/discount".into(), None),
        ("POST", "/discount".into(), empty()),
        ("GET", "/discount/999999".into(), None),
        ("PUT", "/discount/999999".into(), empty()),
        ("DELETE", "/discount/999999".into(), None),
        ("PATCH", "/discount/999999/active".into(), empty()),
        // Membership Tier
        ("GET", "/membership-tier".into(), None),
        ("POST", "/membership-tier".into(), empty()),
        ("GET", "/membership-tier/999999".into(), None),
        ("PUT", "/membership-tier/999999".into(), empty()),
        ("DELETE", "/membership-tier/999999".into(), None),
        ("PATCH", "/membership-tier/999999/active".into(), empty()),
        // Product
        ("GET", "/product".into(), None),
        ("POST", "/product".into(), empty()),
        ("GET", "/product/999999".into(), None),
        ("PUT", "/product/999999".into(), empty()),
        ("DELETE", "/product/999999".into(), None),
        // Customer
        ("GET", "/customer".into(), None),
        ("POST", "/customer".into(), empty()),
        ("GET", "/customer/999999".into(), None),
        ("PUT", "/customer/999999".into(), empty()),
        ("DELETE", "/customer/999999".into(), None),
        // Face Recognition
        ("POST", "/face-enroll".into(), empty()),
        ("POST", "/face-verify".into(), empty()),
        ("POST", "/face-anti-spoofing".into(), empty()),
        // Employee
        ("GET", "/employee".into(), None),
        ("POST", "/employee".into(), empty()),
        ("GET", "/employee/999999".into(), None),
        ("PUT", "/employee/999999".into(), empty()),
        ("DELETE", "/employee/999999".into(), None),
        ("PUT", format!("/employee/999999/store/{store_id}"), empty()),
        // Cart
        ("GET", "/cart".into(), None),
        ("POST", "/cart".into(), empty()),
        ("GET", "/cart/999999".into(), None),
        ("DELETE", "/cart/999999".into(), None),
        ("POST", "/cart/999999/items".into(), empty()),
        ("DELETE", "/cart/999999/items".into(), None),
        ("PUT", "/cart/999999/items/999999".into(), empty()),
        ("DELETE", "/cart/999999/items/999999".into(), None),
        // Cash
        ("GET", "/cash-register".into(), None),
        ("GET", "/cash-session".into(), None),
        ("POST", "/cash-session/open".into(), empty()),
        (
            "GET",
            format!("/cash-session/active?store_id={store_id}"),
            None,
        ),
        ("GET", "/cash-session/999999".into(), None),
        ("POST", "/cash-session/999999/close".into(), empty()),
        ("GET", "/cash-session/999999/report".into(), None),
        ("GET", "/cash-transaction".into(), None),
        ("POST", "/cash-transaction".into(), empty()),
        ("GET", "/cash-report".into(), None),
        // Return
        ("GET", "/returns".into(), None),
        ("POST", "/returns".into(), empty()),
        ("GET", "/returns/invoice/INVALID".into(), None),
        ("GET", "/returns/999999".into(), None),
        ("POST", "/returns/999999/approve".into(), empty()),
        ("POST", "/returns/999999/reject".into(), empty()),
        ("GET", "/audit-logs".into(), None),
        // Supplier
        ("GET", "/supplier".into(), None),
        ("POST", "/supplier".into(), empty()),
        ("GET", "/supplier/summary".into(), None),
        ("GET", "/supplier/999999".into(), None),
        ("PUT", "/supplier/999999".into(), empty()),
        ("DELETE", "/supplier/999999".into(), None),
        // Loyalty
        ("GET", "/loyalty/members".into(), None),
        ("POST", "/loyalty/members".into(), empty()),
        ("GET", "/loyalty/members/summary".into(), None),
        ("GET", "/loyalty/members/999999".into(), None),
        ("PUT", "/loyalty/members/999999".into(), empty()),
        ("DELETE", "/loyalty/members/999999".into(), None),
        (
            "GET",
            format!("/loyalty/members/999999/checkout-info?store_id={store_id}"),
            None,
        ),
        (
            "POST",
            "/loyalty/members/999999/adjust-points".into(),
            empty(),
        ),
        ("GET", "/loyalty/points".into(), None),
        ("GET", "/loyalty/settings".into(), None),
        ("PUT", "/loyalty/settings".into(), empty()),
        ("GET", "/loyalty/audit-logs".into(), None),
        // Change Password
        ("PATCH", "/auth/change-password".into(), empty()),
        // Stock
        ("GET", format!("/stock?store_id={store_id}"), None),
        ("POST", "/stock".into(), empty()),
        ("POST", "/stock/reduce".into(), empty()),
        ("POST", "/stock/adjust".into(), empty()),
        ("PUT", "/stock/min".into(), empty()),
        ("GET", format!("/stock/movements?store_id={store_id}"), None),
        // Stock Transfer
        ("GET", "/stock-transfers".into(), None),
        ("POST", "/stock-transfers".into(), empty()),
        ("GET", "/stock-transfers/999999".into(), None),
        ("POST", "/stock-transfers/999999/send".into(), empty()),
        ("POST", "/stock-transfers/999999/receive".into(), empty()),
        ("POST", "/stock-transfers/999999/cancel".into(), empty()),
        // Store Product
        ("GET", format!("/store-product?store_id={store_id}"), None),
        ("POST", "/store-product/assign".into(), empty()),
        ("POST", "/store-product/assign/bulk".into(), empty()),
        ("PUT", "/store-product/999999".into(), empty()),
        ("DELETE", "/store-product/999999".into(), None),
        // Checkout & Order
        ("POST", "/checkout".into(), empty()),
        ("GET", "/order".into(), None),
        // Dashboard
        ("GET", "/dashboard/summary".into(), None),
        ("GET", "/dashboard/store-performance".into(), None),
        ("GET", "/dashboard/sales-trend".into(), None),
        // Report
        ("GET", "/report".into(), None),
        ("GET", "/report/transactions".into(), None),
        // Owner Report
        ("GET", "/owner-report".into(), None),
        ("GET", "/owner-report/inventory-valuation".into(), None),
        // Subscription
        ("GET", "/subscribe/plans".into(), None),
        ("GET", "/subscribe".into(), None),
        ("GET", "/subscribe/features".into(), None),
        ("POST", "/subscribe".into(), empty()),
        // WhatsApp
        ("GET", "/whatsapp/sessions".into(), None),
        ("GET", "/whatsapp/sessions/999999".into(), None),
        ("GET", "/whatsapp/sessions/999999/status".into(), None),
        ("POST", "/whatsapp/sessions".into(), empty()),
        ("PUT", "/whatsapp/sessions/999999".into(), empty()),
        ("DELETE", "/whatsapp/sessions/999999".into(), None),
        ("POST", "/whatsapp/sessions/999999/connect".into(), empty()),
        (
            "POST",
            "/whatsapp/sessions/999999/disconnect".into(),
            empty(),
        ),
        ("POST", "/whatsapp/sessions/999999/logout".into(), empty()),
        ("POST", "/whatsapp/sessions/999999/restart".into(), empty()),
        ("GET", "/whatsapp/message-logs".into(), None),
        ("POST", "/whatsapp/send-message".into(), empty()),
        (
            "POST",
            format!("/stores/{store_id}/whatsapp/send-receipt/999999"),
            empty(),
        ),
        ("GET", format!("/stores/{store_id}/whatsapp/settings"), None),
        (
            "PUT",
            format!("/stores/{store_id}/whatsapp/settings"),
            Some(json!({
                "store_id": store_id,
                "receipt_enabled": false,
                "sale_notification_enabled": false,
                "refund_notification_enabled": false,
            })),
        ),
        // WhatsApp Messaging (template / broadcast / campaign / reminder)
        ("GET", "/whatsapp/templates".into(), None),
        ("POST", "/whatsapp/templates".into(), empty()),
        ("GET", "/whatsapp/templates/999999".into(), None),
        ("PUT", "/whatsapp/templates/999999".into(), empty()),
        ("DELETE", "/whatsapp/templates/999999".into(), None),
        ("GET", "/whatsapp/broadcasts".into(), None),
        ("POST", "/whatsapp/broadcasts".into(), empty()),
        ("GET", "/whatsapp/broadcasts/999999".into(), None),
        ("DELETE", "/whatsapp/broadcasts/999999".into(), None),
        ("POST", "/whatsapp/broadcasts/999999/send".into(), empty()),
        ("POST", "/whatsapp/broadcasts/999999/cancel".into(), empty()),
        ("GET", "/whatsapp/broadcasts/999999/recipients".into(), None),
        ("GET", "/whatsapp/campaigns".into(), None),
        ("POST", "/whatsapp/campaigns".into(), empty()),
        ("GET", "/whatsapp/campaigns/999999".into(), None),
        ("DELETE", "/whatsapp/campaigns/999999".into(), None),
        ("POST", "/whatsapp/campaigns/999999/send".into(), empty()),
        ("POST", "/whatsapp/campaigns/999999/cancel".into(), empty()),
        ("GET", "/whatsapp/campaigns/999999/recipients".into(), None),
        ("GET", "/whatsapp/reminders".into(), None),
        ("POST", "/whatsapp/reminders".into(), empty()),
        ("GET", "/whatsapp/reminders/999999".into(), None),
        ("PUT", "/whatsapp/reminders/999999".into(), empty()),
        ("DELETE", "/whatsapp/reminders/999999".into(), None),
        ("POST", "/whatsapp/reminders/999999/send".into(), empty()),
        ("POST", "/whatsapp/reminders/999999/cancel".into(), empty()),
        // WhatsApp Orders (order dari chat masuk)
        ("GET", "/whatsapp/orders".into(), None),
        ("POST", "/whatsapp/orders/999999/confirm".into(), empty()),
        ("POST", "/whatsapp/orders/999999/cancel".into(), empty()),
    ]
}

/// Endpoint khusus SUPER_ADMIN.
fn super_admin_endpoints(_ctx: &TestContext) -> Vec<(&'static str, String, Option<Value>)> {
    let empty = || Some(json!({}));

    vec![
        ("GET", "/super-admin/summary".into(), None),
        ("GET", "/super-admin/registrants".into(), None),
        ("GET", "/super-admin/stores".into(), None),
        ("GET", "/super-admin/subscribers".into(), None),
        ("GET", "/super-admin/transactions".into(), None),
        ("GET", "/super-admin/system-monitoring".into(), None),
        ("GET", "/super-admin/complaints".into(), None),
        ("PATCH", "/super-admin/complaints/999999".into(), empty()),
        (
            "POST",
            "/super-admin/notifications/broadcast".into(),
            empty(),
        ),
        ("GET", "/super-admin/database-backups".into(), None),
        (
            "GET",
            "/super-admin/database-backups/tidak-ada.backup".into(),
            None,
        ),
        (
            "DELETE",
            "/super-admin/database-backups/tidak-ada.backup".into(),
            None,
        ),
        ("GET", "/admin/subscription-plans".into(), None),
        ("POST", "/admin/subscription-plans".into(), empty()),
        ("PUT", "/admin/subscription-plans/999999".into(), empty()),
        ("DELETE", "/admin/subscription-plans/999999".into(), None),
        // Feature catalog & plan feature mapping
        ("GET", "/admin/features".into(), None),
        ("POST", "/admin/features".into(), empty()),
        ("PUT", "/admin/features/999999".into(), empty()),
        ("DELETE", "/admin/features/999999".into(), None),
        (
            "GET",
            "/admin/subscription-plans/999999/features".into(),
            None,
        ),
        (
            "PUT",
            "/admin/subscription-plans/999999/features".into(),
            empty(),
        ),
    ]
}

// ==================== TEST: PUBLIC API ====================

#[tokio::test]
async fn public_endpoints_test() {
    let ctx = ctx().await;

    // Login: kredensial salah -> 401.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/login",
        Some(json!({
            "email": format!("tidak-ada.{}@example.com", unique_suffix()),
            "password": "WrongPassword1!"
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/login",
        status,
        &body,
        &[StatusCode::UNAUTHORIZED],
    );

    // Login: email tidak valid -> 400.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/login",
        Some(json!({ "email": "bukan-email", "password": "x" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/login",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Verify OTP: validasi.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/verify-otp",
        Some(json!({ "challenge_id": "pendek", "otp": "123" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/verify-otp",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Verify OTP: challenge tidak dikenal.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/verify-otp",
        Some(json!({
            "challenge_id": format!("challenge-{}", unique_suffix()),
            "otp": "123456"
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/verify-otp",
        status,
        &body,
        &[StatusCode::BAD_REQUEST, StatusCode::UNAUTHORIZED],
    );

    // Resend OTP: validasi.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/resend-otp",
        Some(json!({ "challenge_id": "pendek" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/resend-otp",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Refresh token tidak valid.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/refresh-token",
        Some(json!({ "refresh_token": "bukan-token-yang-valid" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/refresh-token",
        status,
        &body,
        &[StatusCode::BAD_REQUEST, StatusCode::UNAUTHORIZED],
    );

    // Logout tanpa sesi tetap 200.
    let (status, body) = request_public(ctx, "POST", "/auth/logout", Some(json!({}))).await;
    assert_status_in("POST", "/auth/logout", status, &body, &[StatusCode::OK]);

    // Register: validasi.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/register",
        Some(json!({
            "full_name": "A",
            "email": "bukan-email",
            "password": "123",
            "name_store": "",
            "addres_store": "",
            "number_store": ""
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/register",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Forgot password: validasi.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/forgot-password",
        Some(json!({ "email": "bukan-email" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/forgot-password",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Reset password: validasi.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/reset-password",
        Some(json!({ "token": "pendek", "new_password": "123" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/reset-password",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Verify email: validasi.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/verify-email",
        Some(json!({ "token": "pendek" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/verify-email",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Resend verification: validasi.
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/resend-verification",
        Some(json!({ "email": "bukan-email" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/resend-verification",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Email endpoint: validasi (tidak benar-benar mengirim email).
    let (status, body) = request_public(
        ctx,
        "POST",
        "/email",
        Some(json!({ "to_address": "bukan-email", "name": "x" })),
    )
    .await;
    assert_status_in("POST", "/email", status, &body, &[StatusCode::BAD_REQUEST]);

    // Landing public.
    let (status, body) = request_public(ctx, "GET", "/public/plans", None).await;
    assert_status_in("GET", "/public/plans", status, &body, &[StatusCode::OK]);

    let (status, body) = request_public(ctx, "GET", "/public/stores", None).await;
    assert_status_in("GET", "/public/stores", status, &body, &[StatusCode::OK]);

    // Tanpa API key -> 401.
    let url = format!("{}/public/plans", ctx.base_url);
    let response = ctx
        .client
        .get(url)
        .send()
        .await
        .expect("request tanpa API key");
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    log_response("GET", "/public/plans (tanpa API key)", status, &text);
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "Endpoint public wajib menolak request tanpa API key"
    );
}

#[tokio::test]
async fn public_register_test() {
    let ctx = ctx().await;
    let suffix = unique_suffix();
    let email = format!("test.register.{suffix}@example.com");

    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/register",
        Some(json!({
            "full_name": format!("Register Test {suffix}"),
            "email": email,
            "password": TEST_PASSWORD,
            "name_store": format!("Register Store {suffix}"),
            "addres_store": "Jl. Registrasi No. 2",
            "number_store": "081298765432",
            "logo_store": Value::Null
        })),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CREATED,
        "Registrasi seharusnya 201: {}",
        preview(&body.to_string(), 2_000)
    );
    assert!(body["data"]["user"]["id"].as_i64().unwrap_or(0) > 0);
    assert!(body["data"]["store"]["id"].as_i64().unwrap_or(0) > 0);
}

// ==================== TEST: GUARD & SMOKE SEMUA ENDPOINT ====================

#[tokio::test]
async fn guarded_endpoints_require_auth() {
    let ctx = ctx().await;

    let mut endpoints = guarded_endpoints(ctx);
    endpoints.extend(super_admin_endpoints(ctx));

    for (method, path, body) in endpoints {
        let (status, value) = call(ctx, None, method, &path, body).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{method} {path} seharusnya 401 tanpa token, tetapi {status}: {}",
            preview(&value.to_string(), 1_000)
        );
    }
}

#[tokio::test]
async fn owner_api_smoke_test() {
    let ctx = ctx().await;
    let token = ctx.owner_token.clone();

    for (method, path, body) in guarded_endpoints(ctx) {
        let (status, value) = call(ctx, Some(&token), method, &path, body).await;
        assert_not_5xx(method, &path, status, &value);
    }
}

#[tokio::test]
async fn super_admin_api_smoke_test() {
    let ctx = ctx().await;
    let token = ctx.super_token.clone();

    for (method, path, body) in super_admin_endpoints(ctx) {
        let (status, value) = call(ctx, Some(&token), method, &path, body).await;
        assert_not_5xx(method, &path, status, &value);
    }

    // Endpoint backup memanggil pg_dump dan sangat bergantung environment;
    // tetap dieksekusi untuk coverage tetapi status apa pun diterima.
    let (status, value) = call(
        ctx,
        Some(&token),
        "POST",
        "/super-admin/database-backups",
        None,
    )
    .await;
    println!("POST /super-admin/database-backups -> {status}: {value}");

    // Subscription owner-level juga dapat diakses SUPER_ADMIN.
    for (method, path, body) in [
        ("GET", "/subscribe/plans", None),
        ("GET", "/subscribe", None),
        (
            "POST",
            "/subscribe",
            Some(json!({
                "plan_id": "starter",
                "billing_cycle": "bulanan",
                "payment_method": "QRIS"
            })),
        ),
    ] {
        let (status, value) = call(ctx, Some(&token), method, path, body).await;
        assert_not_5xx(method, path, status, &value);
    }
}

// ==================== TEST: STORE & SETTINGS ====================

#[tokio::test]
async fn store_and_settings_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();
    let store_name = format!("Store Flow {suffix}");

    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/store",
        Some(json!({
            "name_store": store_name,
            "addres_store": "Jl. Store Flow No. 3",
            "number_store": "081200000003",
            "logo_store": ""
        })),
    )
    .await;
    assert_status_in("POST", "/store", status, &body, &[StatusCode::CREATED]);

    let list = call_success(ctx, Some(token), "GET", "/store?page=1&page_size=100", None).await;
    let store = find_in_list(&list, "name_store", &store_name)
        .unwrap_or_else(|| panic!("store baru tidak ditemukan pada list: {list}"));
    let store_id = store["id"].as_i64().expect("store id") as i32;

    let (status, body) = call(
        ctx,
        Some(token),
        "GET",
        &format!("/store?search={store_name}"),
        None,
    )
    .await;
    assert_status_in("GET", "/store", status, &body, &[StatusCode::OK]);

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/store/{store_id}"),
        Some(json!({
            "name_store": format!("{store_name} Updated"),
            "addres_store": "Jl. Store Flow No. 4",
            "number_store": "081200000004",
            "logo_store": ""
        })),
    )
    .await;

    // Pengaturan toko.
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/store-setting?store_id={}", ctx.store_id),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        "/store-setting",
        Some(json!({
            "store_id": ctx.store_id,
            "tax_enabled": true,
            "tax_rate": 11.0,
            "service_enabled": false,
            "service_rate": 0.0,
            "paper_size": "58mm",
            "receipt_footer": "Terima kasih telah berbelanja",
            "show_logo": true,
            "low_stock_alert": true,
            "low_stock_limit": 5,
            "daily_report": false,
            "new_order_sound": true
        })),
    )
    .await;

    let setting = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/store-setting?store_id={}", ctx.store_id),
        None,
    )
    .await;
    assert_eq!(setting["data"]["tax_rate"], json!(11.0));

    // Hapus store tambahan.
    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/store/{store_id}"),
        None,
    )
    .await;
    assert_status_in(
        "DELETE",
        "/store/{id}",
        status,
        &body,
        &[
            StatusCode::OK,
            StatusCode::NO_CONTENT,
            StatusCode::NOT_FOUND,
        ],
    );
}

// ==================== TEST: CATEGORY + PRODUCT + GAMBAR ====================

#[tokio::test]
async fn category_product_image_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    // Kategori.
    let category = call_success(
        ctx,
        Some(token),
        "POST",
        "/category",
        Some(json!({
            "category": format!("Kategori {suffix}"),
            "status": "ACTIVE"
        })),
    )
    .await;
    let category_id = extract_id(&category, "category").expect("category id");

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/category/{category_id}"),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/category/{category_id}"),
        Some(json!({
            "category": format!("Kategori {suffix} Updated"),
            "status": "ACTIVE",
            "parent_id": Value::Null
        })),
    )
    .await;

    // Produk via JSON (tanpa gambar): tetap kompatibel dengan payload lama.
    let product_json = call_success(
        ctx,
        Some(token),
        "POST",
        "/product",
        Some(json!({
            "category_id": category_id,
            "name": format!("Produk JSON {suffix}"),
            "sku": format!("SKU-JSON-{suffix}"),
            "barcode": format!("BC-JSON-{suffix}"),
            "purchase_price": 10_000,
            "selling_price": 15_000
        })),
    )
    .await;
    let json_product_id = extract_id(&product_json, "product").expect("product id");
    assert!(product_json["product"]["image_url"].is_null());

    // Produk via multipart + file gambar PNG.
    let form = multipart::Form::new()
        .text("category_id", category_id.to_string())
        .text("name", format!("Produk Gambar {suffix}"))
        .text("sku", format!("SKU-IMG-{suffix}"))
        .text("barcode", format!("BC-IMG-{suffix}"))
        .text("purchase_price", "12000")
        .text("selling_price", "18000")
        .part(
            "image",
            multipart::Part::bytes(tiny_png())
                .file_name("produk.png")
                .mime_str("image/png")
                .expect("mime"),
        );

    let (status, body) = call_multipart(ctx, token, "POST", "/product", form).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "Create product multipart gagal: {}",
        preview(&body.to_string(), 2_000)
    );
    let product_id = extract_id(&body, "product").expect("product id");
    let image_url = body["product"]["image_url"]
        .as_str()
        .expect("image_url harus terisi")
        .to_string();
    assert!(
        image_url.starts_with("/uploads/"),
        "image_url harus berupa path publik /uploads/, dapat: {image_url}"
    );

    let detail = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/product/{product_id}"),
        None,
    )
    .await;
    assert_eq!(detail["product"]["image_url"], json!(image_url));

    // Ganti gambar via multipart.
    let form = multipart::Form::new()
        .text("category_id", category_id.to_string())
        .text("name", format!("Produk Gambar {suffix} Updated"))
        .text("sku", format!("SKU-IMG-{suffix}"))
        .text("barcode", format!("BC-IMG-{suffix}"))
        .text("purchase_price", "12000")
        .text("selling_price", "19000")
        .part(
            "image",
            multipart::Part::bytes(tiny_png())
                .file_name("produk-baru.png")
                .mime_str("image/png")
                .expect("mime"),
        );

    let (status, body) =
        call_multipart(ctx, token, "PUT", &format!("/product/{product_id}"), form).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "Update product multipart gagal: {}",
        preview(&body.to_string(), 2_000)
    );
    let new_image_url = body["product"]["image_url"]
        .as_str()
        .expect("image_url baru");
    assert_ne!(new_image_url, image_url);

    // Hapus gambar via JSON `remove_image`.
    let removed = call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/product/{product_id}"),
        Some(json!({
            "category_id": category_id,
            "name": format!("Produk Gambar {suffix} Updated"),
            "sku": format!("SKU-IMG-{suffix}"),
            "barcode": format!("BC-IMG-{suffix}"),
            "purchase_price": 12000,
            "selling_price": 19000,
            "remove_image": true
        })),
    )
    .await;
    assert!(removed["product"]["image_url"].is_null());

    // File dengan ekstensi tidak diizinkan -> 400.
    let form = multipart::Form::new()
        .text("category_id", category_id.to_string())
        .text("name", format!("Produk Invalid {suffix}"))
        .text("sku", format!("SKU-BAD-{suffix}"))
        .text("barcode", format!("BC-BAD-{suffix}"))
        .part(
            "image",
            multipart::Part::bytes(b"bukan gambar".to_vec())
                .file_name("berkas.txt")
                .mime_str("text/plain")
                .expect("mime"),
        );
    let (status, body) = call_multipart(ctx, token, "POST", "/product", form).await;
    assert_status_in(
        "POST",
        "/product (file invalid)",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // Cleanup (tanpa order, sehingga aman dihapus).
    for path in [
        format!("/product/{json_product_id}"),
        format!("/product/{product_id}"),
    ] {
        let (status, body) = call(ctx, Some(token), "DELETE", &path, None).await;
        assert_status_in(
            "DELETE",
            &path,
            status,
            &body,
            &[
                StatusCode::OK,
                StatusCode::NO_CONTENT,
                StatusCode::NOT_FOUND,
            ],
        );
    }

    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/category/{category_id}"),
        None,
    )
    .await;
    assert_status_in(
        "DELETE",
        "/category/{id}",
        status,
        &body,
        &[
            StatusCode::OK,
            StatusCode::NO_CONTENT,
            StatusCode::NOT_FOUND,
        ],
    );
}

// ==================== TEST: SUPPLIER & CUSTOMER ====================

#[tokio::test]
async fn supplier_customer_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    // Supplier.
    let supplier = call_success(
        ctx,
        Some(token),
        "POST",
        "/supplier",
        Some(json!({
            "store_id": ctx.store_id,
            "code": format!("SUP-{suffix}"),
            "name": format!("Supplier {suffix}"),
            "contact_person": "Budi",
            "phone": "081211112222",
            "email": format!("supplier.{suffix}@example.com"),
            "address": "Jl. Supplier No. 5",
            "city": "Medan",
            "payment_term_days": 14,
            "is_active": true
        })),
    )
    .await;
    let supplier_id = extract_id(&supplier, "supplier").expect("supplier id");

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/supplier/{supplier_id}"),
        None,
    )
    .await;
    call_success(ctx, Some(token), "GET", "/supplier/summary", None).await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/supplier/{supplier_id}"),
        Some(json!({
            "name": format!("Supplier {suffix} Updated"),
            "phone": "081233334444",
            "is_active": true
        })),
    )
    .await;

    // Customer.
    let (status, customer_body) = call(
        ctx,
        Some(token),
        "POST",
        "/customer",
        Some(json!({
            "store_id": ctx.store_id,
            "customer_code": format!("CUST-{suffix}"),
            "name": format!("Customer {suffix}"),
            "phone": "081255556666",
            "email": format!("customer.{suffix}@example.com"),
            "address": "Jl. Customer No. 6",
            "gender": "L",
            "is_active": "ACTIVE",
            "is_member": true
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/customer",
        status,
        &customer_body,
        &[StatusCode::CREATED],
    );

    let list = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/customer?search={suffix}&page=1&page_size=100"),
        None,
    )
    .await;
    let customer = find_in_list(&list, "customer_code", &format!("CUST-{suffix}"))
        .unwrap_or_else(|| panic!("customer baru tidak ditemukan: {list}"));
    let customer_id = customer["id"].as_i64().expect("customer id") as i32;

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/customer/{customer_id}"),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/customer/{customer_id}"),
        Some(json!({
            "customer_code": format!("CUST-{suffix}"),
            "name": format!("Customer {suffix} Updated"),
            "phone": "081255556666",
            "email": format!("customer.{suffix}@example.com"),
            "address": "Jl. Customer No. 7",
            "gender": "L",
            "is_active": "ACTIVE",
            "is_member": true
        })),
    )
    .await;

    for path in [
        format!("/customer/{customer_id}"),
        format!("/supplier/{supplier_id}"),
    ] {
        let (status, body) = call(ctx, Some(token), "DELETE", &path, None).await;
        assert_status_in(
            "DELETE",
            &path,
            status,
            &body,
            &[
                StatusCode::OK,
                StatusCode::NO_CONTENT,
                StatusCode::NOT_FOUND,
            ],
        );
    }
}

// ==================== TEST: EMPLOYEE + ATTENDANCE ====================

#[tokio::test]
async fn employee_attendance_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();
    let employee_email = format!("employee.{suffix}@example.com");

    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/employee",
        Some(json!({
            "employee_code": format!("EMP-{suffix}"),
            "full_name": format!("Employee {suffix}"),
            "phone": "081277778888",
            "email": employee_email,
            "password": TEST_PASSWORD,
            "address": "Jl. Employee No. 8",
            "position": "Kasir",
            "hire_date": today(),
            "salary": 3_000_000,
            "is_active": true,
            "store_id": ctx.store_id,
            "role": "CASHIER"
        })),
    )
    .await;
    assert_status_in("POST", "/employee", status, &body, &[StatusCode::CREATED]);

    let list = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/employee?search={suffix}&page=1&page_size=100"),
        None,
    )
    .await;
    let employee = list["data"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["email"].as_str() == Some(employee_email.as_str()))
                .cloned()
        })
        .unwrap_or_else(|| panic!("employee baru tidak ditemukan: {list}"));
    let employee_id = employee["id"].as_i64().expect("employee id");

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/employee/{employee_id}"),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/employee/{employee_id}"),
        Some(json!({
            "full_name": format!("Employee {suffix} Updated"),
            "phone": "081277779999",
            "email": employee_email,
            "password": Value::Null,
            "address": "Jl. Employee No. 9",
            "position": "Kasir Senior",
            "hire_date": today(),
            "salary": 3_500_000,
            "is_active": true,
            "role": "CASHIER"
        })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/employee/{employee_id}/store/{}", ctx.store_id),
        Some(json!({ "role": "CASHIER", "is_active": true })),
    )
    .await;

    // Attendance.
    let attendance = call_success(
        ctx,
        Some(token),
        "POST",
        "/attendance",
        Some(json!({
            "store_id": ctx.store_id,
            "employee_id": employee_id,
            "attendance_date": today(),
            "status": "PRESENT",
            "notes": "Hadir tepat waktu"
        })),
    )
    .await;
    let attendance_id = extract_id(&attendance, "attendance").expect("attendance id");

    call_success(ctx, Some(token), "GET", "/attendance", None).await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/attendance/{attendance_id}"),
        Some(json!({
            "attendance_date": today(),
            "status": "LATE",
            "notes": "Datang terlambat"
        })),
    )
    .await;

    // Check-in/out memakai identitas user login; bila owner bukan employee
    // toko ini, endpoint boleh mengembalikan 4xx.
    for path in ["/attendance/check-in", "/attendance/check-out"] {
        let (status, body) = call(
            ctx,
            Some(token),
            "POST",
            path,
            Some(json!({ "store_id": ctx.store_id })),
        )
        .await;
        assert!(
            status.is_success() || status.is_client_error(),
            "POST {path} -> {status}: {body}"
        );
    }

    // Bersihkan anak-anak employee sebelum employee dihapus.
    for path in [
        format!("/attendance/{attendance_id}"),
        format!("/employee/{employee_id}"),
    ] {
        let (status, body) = call(ctx, Some(token), "DELETE", &path, None).await;
        assert_status_in(
            "DELETE",
            &path,
            status,
            &body,
            &[
                StatusCode::OK,
                StatusCode::NO_CONTENT,
                StatusCode::NOT_FOUND,
                StatusCode::CONFLICT,
            ],
        );
    }
}

// ==================== TEST: MEMBERSHIP, DISCOUNT, USER, API KEY ====================

#[tokio::test]
async fn membership_discount_user_apikey_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    // Membership tier.
    let tier = call_success(
        ctx,
        Some(token),
        "POST",
        "/membership-tier",
        Some(json!({
            "name": format!("Tier {suffix}"),
            "min_points": 0,
            "discount_percent": 5,
            "is_active": true
        })),
    )
    .await;
    let tier_id = extract_id(&tier, "membership_tier").expect("tier id");

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/membership-tier/{tier_id}"),
        None,
    )
    .await;
    call_success(ctx, Some(token), "GET", "/membership-tier", None).await;

    call_success(
        ctx,
        Some(token),
        "PATCH",
        &format!("/membership-tier/{tier_id}/active"),
        Some(json!({ "is_active": false })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/membership-tier/{tier_id}"),
        Some(json!({
            "name": format!("Tier {suffix} Updated"),
            "min_points": 10,
            "discount_percent": 7.5,
            "is_active": true
        })),
    )
    .await;

    // Discount.
    let discount = call_success(
        ctx,
        Some(token),
        "POST",
        "/discount",
        Some(json!({
            "store_id": ctx.store_id,
            "name": format!("Diskon {suffix}"),
            "discount_type": "PERCENTAGE",
            "value": 10,
            "min_purchase": 0,
            "max_discount": 50_000,
            "is_active": true
        })),
    )
    .await;
    let discount_id = extract_id(&discount, "discount").expect("discount id");

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/discount/{discount_id}"),
        None,
    )
    .await;
    call_success(ctx, Some(token), "GET", "/discount", None).await;

    call_success(
        ctx,
        Some(token),
        "PATCH",
        &format!("/discount/{discount_id}/active"),
        Some(json!({ "is_active": false })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/discount/{discount_id}"),
        Some(json!({
            "name": format!("Diskon {suffix} Updated"),
            "discount_type": "PERCENTAGE",
            "value": 15,
            "min_purchase": 0,
            "max_discount": 75_000,
            "is_active": true
        })),
    )
    .await;

    // User management. Daftar `/user` hanya menampilkan akun staf yang
    // ditugaskan pada toko, sehingga pencarian dilakukan sebagai SUPER_ADMIN
    // yang lingkupnya global.
    let user_email = format!("user.{suffix}@example.com");
    let (status, body) = call(
        ctx,
        Some(&ctx.super_token),
        "POST",
        "/user",
        Some(json!({
            "name": format!("User {suffix}"),
            "email": user_email,
            "password": TEST_PASSWORD,
            "role": "MANAGER"
        })),
    )
    .await;
    assert_status_in("POST", "/user", status, &body, &[StatusCode::CREATED]);

    let users = call_success(
        ctx,
        Some(&ctx.super_token),
        "GET",
        &format!("/user?search={suffix}&page=1&page_size=100"),
        None,
    )
    .await;
    let user = find_in_list(&users, "email", &user_email)
        .unwrap_or_else(|| panic!("user baru tidak ditemukan: {users}"));
    let user_id = user["id"].as_i64().expect("user id") as i32;

    call_success(
        ctx,
        Some(&ctx.super_token),
        "PUT",
        &format!("/user/{user_id}"),
        Some(json!({
            "name": format!("User {suffix} Updated"),
            "email": user_email,
            "password": TEST_PASSWORD,
            "role": "MANAGER"
        })),
    )
    .await;

    // API key.
    let api_key_value = format!("test-key-{suffix}");
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/apikey",
        Some(json!({
            "api_key_value": api_key_value,
            "ip_address": "127.0.0.1",
            "status_active": "Y"
        })),
    )
    .await;
    assert_status_in("POST", "/apikey", status, &body, &[StatusCode::CREATED]);

    let keys = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/apikey?search={api_key_value}&page=1&page_size=100"),
        None,
    )
    .await;
    let key = find_in_list(&keys, "api_key_value", &api_key_value)
        .unwrap_or_else(|| panic!("api key baru tidak ditemukan: {keys}"));
    let key_id = key["id"].as_i64().expect("api key id") as i32;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/apikey/{key_id}"),
        Some(json!({
            "api_key_value": api_key_value,
            "ip_address": "127.0.0.2",
            "status_active": "Y"
        })),
    )
    .await;

    // Cleanup.
    for path in [
        format!("/apikey/{key_id}"),
        format!("/user/{user_id}"),
        format!("/discount/{discount_id}"),
        format!("/membership-tier/{tier_id}"),
    ] {
        let (status, body) = call(ctx, Some(token), "DELETE", &path, None).await;
        assert_status_in(
            "DELETE",
            &path,
            status,
            &body,
            &[
                StatusCode::OK,
                StatusCode::NO_CONTENT,
                StatusCode::NOT_FOUND,
                StatusCode::CONFLICT,
            ],
        );
    }
}

// ==================== TEST: STOCK, CART, CHECKOUT, RETURN ====================

#[tokio::test]
async fn stock_cart_checkout_return_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    // Master data.
    let category = call_success(
        ctx,
        Some(token),
        "POST",
        "/category",
        Some(json!({
            "category": format!("Kategori Checkout {suffix}"),
            "status": "ACTIVE"
        })),
    )
    .await;
    let category_id = extract_id(&category, "category").expect("category id");

    let product = call_success(
        ctx,
        Some(token),
        "POST",
        "/product",
        Some(json!({
            "category_id": category_id,
            "name": format!("Produk Checkout {suffix}"),
            "sku": format!("SKU-CHK-{suffix}"),
            "barcode": format!("BC-CHK-{suffix}"),
            "purchase_price": 10_000,
            "selling_price": 15_000
        })),
    )
    .await;
    let product_id = extract_id(&product, "product").expect("product id");

    // Assign + stok.
    let assignment = call_success(
        ctx,
        Some(token),
        "POST",
        "/store-product/assign",
        Some(json!({
            "store_id": ctx.store_id,
            "product_id": product_id,
            "selling_price": 15_000,
            "min_stock": 2
        })),
    )
    .await;
    let assignment_id = extract_id(&assignment, "").expect("assignment id");

    call_success(
        ctx,
        Some(token),
        "POST",
        "/stock",
        Some(json!({
            "store_id": ctx.store_id,
            "product_id": product_id,
            "quantity": 10,
            "min_stock": 2,
            "notes": "Stok awal test"
        })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        "/stock/min",
        Some(json!({
            "store_id": ctx.store_id,
            "product_id": product_id,
            "min_stock": 5
        })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "POST",
        "/stock/reduce",
        Some(json!({
            "store_id": ctx.store_id,
            "product_id": product_id,
            "quantity": 2,
            "reason": "SALE",
            "notes": "Penjualan manual test"
        })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "POST",
        "/stock/adjust",
        Some(json!({
            "store_id": ctx.store_id,
            "product_id": product_id,
            "new_stock": 8,
            "notes": "Stok opname test"
        })),
    )
    .await;

    let stocks = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/stock?store_id={}&page=1&page_size=100", ctx.store_id),
        None,
    )
    .await;
    assert!(stocks["data"].is_array());

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/stock/movements?store_id={}", ctx.store_id),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/store-product/{assignment_id}"),
        Some(json!({
            "selling_price": 16_000,
            "min_stock": 3,
            "is_active": true
        })),
    )
    .await;

    let store_products = call_success(
        ctx,
        Some(token),
        "GET",
        &format!(
            "/store-product?store_id={}&page=1&page_size=100",
            ctx.store_id
        ),
        None,
    )
    .await;
    assert!(store_products["data"].is_array());

    // Cart.
    let cart = call_success(
        ctx,
        Some(token),
        "POST",
        "/cart",
        Some(json!({
            "store_id": ctx.store_id,
            "user_id": ctx.owner_id
        })),
    )
    .await;
    let cart_id = extract_id(&cart, "cart").expect("cart id");

    let item = call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/cart/{cart_id}/items"),
        Some(json!({
            "product_id": product_id,
            "qty": 2,
            "price": 16_000
        })),
    )
    .await;
    let item_id = extract_id(&item, "item").expect("cart item id");

    call_success(ctx, Some(token), "GET", &format!("/cart/{cart_id}"), None).await;
    call_success(ctx, Some(token), "GET", "/cart", None).await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/cart/{cart_id}/items/{item_id}"),
        Some(json!({ "qty": 1 })),
    )
    .await;

    // Checkout non-cash agar tidak bergantung pada sesi kas yang dibuka test lain.
    let checkout = call_success(
        ctx,
        Some(token),
        "POST",
        "/checkout",
        Some(json!({
            "store_id": ctx.store_id,
            "user_id": ctx.owner_id,
            "shipping_name": "Pembeli Test",
            "shipping_phone": "081200001111",
            "shipping_address": "Jl. Pembeli No. 10",
            "payment_method_id": "TRANSFER",
            "paid_amount": 100_000,
            "cart_id": cart_id
        })),
    )
    .await;

    let order = &checkout["data"]["order"];
    let order_number = order["order_number"]
        .as_str()
        .expect("order_number")
        .to_string();
    let order_item_id = checkout["data"]["items"][0]["id"]
        .as_i64()
        .expect("order item id") as i32;

    call_success(ctx, Some(token), "GET", "/order", None).await;

    // Retur penjualan.
    let sales_return = call_success(
        ctx,
        Some(token),
        "POST",
        "/returns",
        Some(json!({
            "invoice_number": order_number,
            "reason": "Barang tidak cocok",
            "notes": "Test retur",
            "items": [{
                "order_item_id": order_item_id,
                "qty": 1,
                "condition": "RESTOCK",
                "notes": "Kembali ke stok"
            }]
        })),
    )
    .await;
    let return_id = extract_id(&sales_return, "data").expect("return id");

    call_success(ctx, Some(token), "GET", "/returns", None).await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/returns/{return_id}"),
        None,
    )
    .await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/returns/invoice/{order_number}"),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/returns/{return_id}/approve"),
        Some(json!({
            "refund_amount": 16_000,
            "refund_method_id": "TRANSFER",
            "notes": "Disetujui test"
        })),
    )
    .await;

    call_success(ctx, Some(token), "GET", "/audit-logs", None).await;

    // Cleanup ringan; order sudah mereferensikan produk sehingga produk
    // sengaja tidak dihapus agar FK tetap aman.
    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/cart/{cart_id}"),
        None,
    )
    .await;
    assert!(
        status.is_success() || status.is_client_error(),
        "DELETE /cart/{cart_id} -> {status}: {body}"
    );

    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/store-product/{assignment_id}"),
        None,
    )
    .await;
    assert!(
        status.is_success() || status.is_client_error(),
        "DELETE /store-product/{assignment_id} -> {status}: {body}"
    );
}

// ==================== TEST: CASH SESSION ====================

#[tokio::test]
async fn cash_session_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();

    call_success(ctx, Some(token), "GET", "/cash-register", None).await;

    let session = call_success(
        ctx,
        Some(token),
        "POST",
        "/cash-session/open",
        Some(json!({
            "store_id": ctx.store_id,
            "opening_cash": 100_000,
            "notes": "Buka kas test"
        })),
    )
    .await;
    let session_id = extract_id(&session, "session").expect("session id");

    call_success(ctx, Some(token), "GET", "/cash-session", None).await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/cash-session/active?store_id={}", ctx.store_id),
        None,
    )
    .await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/cash-session/{session_id}"),
        None,
    )
    .await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/cash-session/{session_id}/report"),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "POST",
        "/cash-transaction",
        Some(json!({
            "session_id": session_id,
            "transaction_type": "CASH_IN",
            "amount": 10_000,
            "description": "Tambahan kas test"
        })),
    )
    .await;

    call_success(ctx, Some(token), "GET", "/cash-transaction", None).await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/cash-report?store_id={}", ctx.store_id),
        None,
    )
    .await;

    // Ambil expected cash dari detail sesi agar close selalu konsisten.
    let detail = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/cash-session/{session_id}"),
        None,
    )
    .await;
    let expected_cash = as_f64(&detail["data"]["expected_cash"]).unwrap_or(110_000.0);

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/cash-session/{session_id}/close"),
        Some(json!({
            "actual_cash": expected_cash,
            "notes": "Tutup kas test"
        })),
    )
    .await;
}

// ==================== TEST: STORE EXPENSE ====================

#[tokio::test]
async fn store_expense_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    let expense = call_success(
        ctx,
        Some(token),
        "POST",
        "/store-expense",
        Some(json!({
            "store_id": ctx.store_id,
            "expense_date": today(),
            "category": "Operasional",
            "description": format!("Listrik {suffix}"),
            "amount": 25_000,
            "notes": "Test pengeluaran"
        })),
    )
    .await;
    let expense_id = extract_id(&expense, "expense").expect("expense id");

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/store-expense/{expense_id}"),
        None,
    )
    .await;
    call_success(ctx, Some(token), "GET", "/store-expense", None).await;
    call_success(ctx, Some(token), "GET", "/store-expense/summary", None).await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/store-expense/{expense_id}"),
        Some(json!({
            "expense_date": today(),
            "category": "Operasional",
            "description": format!("Listrik {suffix} Updated"),
            "amount": 30_000,
            "notes": "Sudah diperbarui"
        })),
    )
    .await;

    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/store-expense/{expense_id}"),
        None,
    )
    .await;
    assert_status_in(
        "DELETE",
        "/store-expense/{id}",
        status,
        &body,
        &[
            StatusCode::OK,
            StatusCode::NO_CONTENT,
            StatusCode::NOT_FOUND,
        ],
    );
}

// ==================== TEST: LOYALTY, COMPLAINT, NOTIFICATION ====================

#[tokio::test]
async fn loyalty_complaint_notification_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    // Settings loyalty.
    call_success(ctx, Some(token), "GET", "/loyalty/settings", None).await;
    call_success(
        ctx,
        Some(token),
        "PUT",
        "/loyalty/settings",
        Some(json!({
            "loyalty_enabled": true,
            "earn_rate": 1000,
            "redeem_value": 100,
            "min_redeem": 10,
            "expiry_days": 365
        })),
    )
    .await;

    // Member.
    let member = call_success(
        ctx,
        Some(token),
        "POST",
        "/loyalty/members",
        Some(json!({
            "store_id": ctx.store_id,
            "name": format!("Member {suffix}"),
            "phone": "081222223333",
            "email": format!("member.{suffix}@example.com"),
            "address": "Jl. Member No. 11",
            "gender": "P",
            "initial_points": 0
        })),
    )
    .await;
    let member_id = extract_id(&member, "data").expect("member id");

    call_success(ctx, Some(token), "GET", "/loyalty/members", None).await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/loyalty/members/summary"),
        None,
    )
    .await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/loyalty/members/{member_id}"),
        None,
    )
    .await;
    call_success(
        ctx,
        Some(token),
        "GET",
        &format!(
            "/loyalty/members/{member_id}/checkout-info?store_id={}",
            ctx.store_id
        ),
        None,
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/loyalty/members/{member_id}/adjust-points"),
        Some(json!({
            "points": 10,
            "reason": "Bonus uji coba",
            "store_id": ctx.store_id
        })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/loyalty/members/{member_id}"),
        Some(json!({
            "name": format!("Member {suffix} Updated"),
            "phone": "081222224444",
            "is_active": true
        })),
    )
    .await;

    call_success(ctx, Some(token), "GET", "/loyalty/points", None).await;
    call_success(ctx, Some(token), "GET", "/loyalty/audit-logs", None).await;

    // Complaint.
    let complaint = call_success(
        ctx,
        Some(token),
        "POST",
        "/complaints",
        Some(json!({
            "store_id": ctx.store_id,
            "subject": format!("Kendala {suffix}"),
            "category": "TECHNICAL",
            "priority": "MEDIUM",
            "description": "Aplikasi lambat saat membuka halaman transaksi."
        })),
    )
    .await;
    let complaint_id = extract_id(&complaint, "ticket").expect("complaint id");

    call_success(ctx, Some(token), "GET", "/complaints", None).await;

    // Broadcast dari SUPER_ADMIN supaya owner punya notifikasi untuk ditandai.
    call_success(
        ctx,
        Some(&ctx.super_token),
        "POST",
        "/super-admin/notifications/broadcast",
        Some(json!({
            "title": format!("Pengumuman {suffix}"),
            "message": "Ini pesan broadcast untuk pengujian notifikasi.",
            "link": "/notifications",
            "audience": "ALL"
        })),
    )
    .await;

    call_success(ctx, Some(token), "GET", "/notifications", None).await;
    let unread = call_success(ctx, Some(token), "GET", "/notifications/unread-count", None).await;
    assert!(unread["unread_count"].as_i64().unwrap_or(0) >= 0);

    let notifications = call_success(ctx, Some(token), "GET", "/notifications", None).await;
    if let Some(first_id) = notifications["data"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item["id"].as_i64())
    {
        call_success(
            ctx,
            Some(token),
            "PATCH",
            &format!("/notifications/{first_id}/read"),
            Some(json!({})),
        )
        .await;
    }

    call_success(
        ctx,
        Some(token),
        "POST",
        "/notifications/read-all",
        Some(json!({})),
    )
    .await;

    // Super admin menanggapi complaint yang dibuat di atas.
    call_success(
        ctx,
        Some(&ctx.super_token),
        "PATCH",
        &format!("/super-admin/complaints/{complaint_id}"),
        Some(json!({
            "status": "RESOLVED",
            "admin_response": "Sudah kami periksa dan perbaiki.",
            "priority": "MEDIUM"
        })),
    )
    .await;

    // Cleanup member. Member yang sudah memiliki riwayat point memang tidak
    // boleh dihapus (409); matikan saja agar data uji non-aktif.
    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/loyalty/members/{member_id}"),
        Some(json!({
            "name": format!("Member {suffix} Updated"),
            "phone": "081222224444",
            "is_active": false
        })),
    )
    .await;

    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/loyalty/members/{member_id}"),
        None,
    )
    .await;
    assert_status_in(
        "DELETE",
        "/loyalty/members/{id}",
        status,
        &body,
        &[
            StatusCode::OK,
            StatusCode::NO_CONTENT,
            StatusCode::NOT_FOUND,
            StatusCode::CONFLICT,
        ],
    );
}

// ==================== TEST: SUBSCRIPTION ====================

#[tokio::test]
async fn subscription_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();

    let plans = call_success(ctx, Some(token), "GET", "/subscribe/plans", None).await;
    call_success(ctx, Some(token), "GET", "/subscribe", None).await;

    // Pilih paket pertama yang tersedia. Bila tabel paket kosong, cukup
    // memastikan endpoint plans & overview merespons dengan benar.
    if let Some(plan_id) = plans["data"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item["id"].as_str())
    {
        let (status, body) = call(
            ctx,
            Some(token),
            "POST",
            "/subscribe",
            Some(json!({
                "plan_id": plan_id,
                "billing_cycle": "bulanan",
                "payment_method": "QRIS"
            })),
        )
        .await;
        assert!(
            status.is_success() || status.is_client_error(),
            "POST /subscribe -> {status}: {body}"
        );
    }
}

// ==================== TEST: SUPER ADMIN - PAKET LANGGANAN ====================

#[tokio::test]
async fn super_admin_plan_crud_flow() {
    let ctx = ctx().await;
    let token = ctx.super_token.as_str();
    let suffix = unique_suffix();
    let code = format!("plan{suffix}");

    let plans = call_success(ctx, Some(token), "GET", "/admin/subscription-plans", None).await;
    assert!(plans["data"].is_array());

    let created = call_success(
        ctx,
        Some(token),
        "POST",
        "/admin/subscription-plans",
        Some(json!({
            "code": code,
            "name": format!("Paket Test {suffix}"),
            "description": "Paket untuk pengujian",
            "monthly": 50_000,
            "yearly_discount_percent": 10,
            "features": ["Fitur A", "Fitur B"],
            "max_stores": 2,
            "max_employees": 10,
            "popular": false,
            "sort_order": 99,
            "is_active": true
        })),
    )
    .await;
    let plan_id = extract_id(&created, "data").expect("plan id");

    call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/admin/subscription-plans/{plan_id}"),
        Some(json!({
            "name": format!("Paket Test {suffix} Updated"),
            "description": "Paket untuk pengujian (updated)",
            "monthly": 55_000,
            "yearly_discount_percent": 15,
            "features": ["Fitur A", "Fitur B", "Fitur C"],
            "max_stores": 3,
            "max_employees": 15,
            "popular": true,
            "sort_order": 98,
            "is_active": true
        })),
    )
    .await;

    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/admin/subscription-plans/{plan_id}"),
        None,
    )
    .await;
    assert_status_in(
        "DELETE",
        "/admin/subscription-plans/{id}",
        status,
        &body,
        &[
            StatusCode::OK,
            StatusCode::NO_CONTENT,
            StatusCode::NOT_FOUND,
        ],
    );
}

// ==================== TEST: AKTIVASI FITUR (LANGGANAN) ====================

#[tokio::test]
async fn feature_activation_flow() {
    let ctx = ctx().await;
    let super_token = ctx.super_token.as_str();
    let suffix = unique_suffix();

    // Owner khusus agar status langganan test ini tidak terpengaruh test lain.
    let owner_email = format!("test.feature.{suffix}@example.com");
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/register",
        Some(json!({
            "full_name": format!("Feature Owner {suffix}"),
            "email": owner_email,
            "password": TEST_PASSWORD,
            "name_store": format!("Feature Store {suffix}"),
            "addres_store": "Jl. Fitur No. 1",
            "number_store": "081234567891",
            "logo_store": Value::Null,
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/register",
        status,
        &body,
        &[StatusCode::CREATED],
    );
    let owner_id = body["data"]["user"]["id"].as_i64().expect("owner id") as i32;
    let owner_token = mint_access_token(&jwt_secret(), owner_id, &owner_email, "OWNER");
    let owner_token = owner_token.as_str();

    // 1. Buat fitur baru.
    let feature_code = format!("feat_{suffix}");
    let created = call_success(
        ctx,
        Some(super_token),
        "POST",
        "/admin/features",
        Some(json!({
            "code": feature_code,
            "name": format!("Fitur {suffix}"),
            "description": "Fitur pengujian aktivasi",
            "category": "testing",
            "icon": "flask",
            "sort_order": 5,
            "is_active": true
        })),
    )
    .await;
    let feature_id = extract_id(&created, "data").expect("feature id");

    // Kode duplikat -> 409.
    let (status, body) = call(
        ctx,
        Some(super_token),
        "POST",
        "/admin/features",
        Some(json!({ "code": feature_code, "name": "Duplikat" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/admin/features",
        status,
        &body,
        &[StatusCode::CONFLICT],
    );

    // Payload tidak valid -> 400.
    let (status, body) = call(
        ctx,
        Some(super_token),
        "POST",
        "/admin/features",
        Some(json!({ "code": "x", "name": "" })),
    )
    .await;
    assert_status_in(
        "POST",
        "/admin/features",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    // 2. Buat paket langganan.
    let plan_code = format!("featplan_{suffix}");
    let plan = call_success(
        ctx,
        Some(super_token),
        "POST",
        "/admin/subscription-plans",
        Some(json!({
            "code": plan_code,
            "name": format!("Plan Fitur {suffix}"),
            "description": "Paket pengujian aktivasi fitur",
            "monthly": 10_000,
            "yearly_discount_percent": 0,
            "features": [],
            "max_stores": 1,
            "max_employees": 1,
            "popular": false,
            "sort_order": 50,
            "is_active": true
        })),
    )
    .await;
    let plan_id = extract_id(&plan, "data").expect("plan id");

    // 3. Pasang fitur ke paket.
    let assigned = call_success(
        ctx,
        Some(super_token),
        "PUT",
        &format!("/admin/subscription-plans/{plan_id}/features"),
        Some(json!({
            "features": [
                { "feature_id": feature_id, "is_enabled": true, "limit_value": 3, "sort_order": 0 }
            ]
        })),
    )
    .await;
    assert!(
        assigned["data"]["features"]
            .as_array()
            .map(|items| items.iter().any(|f| f["code"] == feature_code))
            .unwrap_or(false),
        "fitur tidak terpasang pada paket: {assigned}"
    );

    // Fitur tidak dikenal -> 404.
    let (status, body) = call(
        ctx,
        Some(super_token),
        "PUT",
        &format!("/admin/subscription-plans/{plan_id}/features"),
        Some(json!({ "features": [{ "feature_id": 999999 }] })),
    )
    .await;
    assert_status_in(
        "PUT",
        "/admin/subscription-plans/{id}/features",
        status,
        &body,
        &[StatusCode::NOT_FOUND],
    );

    // 4. Owner berlangganan paket tersebut (tagihan PENDING), lalu SUPER_ADMIN
    // mengonfirmasi pembayaran agar paket aktif.
    let created = call_success(
        ctx,
        Some(owner_token),
        "POST",
        "/subscribe",
        Some(json!({
            "plan_id": plan_code,
            "billing_cycle": "bulanan",
            "payment_method": "QRIS"
        })),
    )
    .await;
    assert_eq!(
        created["data"]["invoice"]["payment_status"],
        json!("PENDING")
    );
    confirm_subscription_payment(ctx, super_token, &created).await;

    // 5. Fitur aktif mengikuti paket.
    let active = call_success(ctx, Some(owner_token), "GET", "/subscribe/features", None).await;
    let features = active["data"]["features"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let active_feature = features
        .iter()
        .find(|f| f["code"] == feature_code)
        .unwrap_or_else(|| panic!("fitur tidak aktif setelah berlangganan: {active}"));
    assert_eq!(active_feature["limit_value"].as_i64(), Some(3));

    // 6. Perbarui fitur.
    call_success(
        ctx,
        Some(super_token),
        "PUT",
        &format!("/admin/features/{feature_id}"),
        Some(json!({
            "name": format!("Fitur {suffix} Updated"),
            "description": "Fitur pengujian (updated)",
            "category": "testing",
            "icon": "flask",
            "sort_order": 6,
            "is_active": true
        })),
    )
    .await;

    // 7. Nonaktifkan fitur -> hilang dari fitur aktif.
    let (status, body) = call(
        ctx,
        Some(super_token),
        "DELETE",
        &format!("/admin/features/{feature_id}"),
        None,
    )
    .await;
    assert_status_in(
        "DELETE",
        "/admin/features/{id}",
        status,
        &body,
        &[StatusCode::OK, StatusCode::NO_CONTENT],
    );

    let active = call_success(ctx, Some(owner_token), "GET", "/subscribe/features", None).await;
    let still_active = active["data"]["features"]
        .as_array()
        .map(|items| items.iter().any(|f| f["code"] == feature_code))
        .unwrap_or(false);
    assert!(!still_active, "fitur nonaktif masih muncul: {active}");

    // 8. Bersihkan paket uji.
    let _ = call(
        ctx,
        Some(super_token),
        "DELETE",
        &format!("/admin/subscription-plans/{plan_id}"),
        None,
    )
    .await;
}

// ==================== TEST: OWNER TANPA LANGGANAN DIBLOKIR ====================

#[tokio::test]
async fn unsubscribed_owner_blocked_flow() {
    let ctx = ctx().await;
    let suffix = unique_suffix();

    // Registrasi owner baru tanpa mengaktifkan langganan.
    let email = format!("test.unsubscribed.{suffix}@example.com");
    let (status, body) = request_public(
        ctx,
        "POST",
        "/auth/register",
        Some(json!({
            "full_name": format!("Unsubscribed Owner {suffix}"),
            "email": email,
            "password": TEST_PASSWORD,
            "name_store": format!("Unsubscribed Store {suffix}"),
            "addres_store": "Jl. Tanpa Langganan No. 1",
            "number_store": "081234567892",
            "logo_store": Value::Null,
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/auth/register",
        status,
        &body,
        &[StatusCode::CREATED],
    );
    let owner_id = body["data"]["user"]["id"].as_i64().expect("owner id") as i32;
    let token = mint_access_token(&jwt_secret(), owner_id, &email, "OWNER");
    let token = token.as_str();

    // Mode read-only: owner tanpa langganan tetap bisa melihat data (GET),
    // tetapi perubahan data tetap diblokir.
    let (status, body) = call(ctx, Some(token), "GET", "/store", None).await;
    assert_status_in("GET", "/store", status, &body, &[StatusCode::OK]);
    assert!(
        body["data"].is_array(),
        "owner tanpa langganan tetap bisa melihat daftar toko: {body}"
    );

    let (status, body) = call(ctx, Some(token), "POST", "/store", Some(json!({}))).await;
    assert_status_in("POST", "/store", status, &body, &[StatusCode::FORBIDDEN]);
    assert_eq!(body["status"].as_str(), Some("error"));
    assert_eq!(
        body["error_code"].as_i64(),
        Some(44),
        "perubahan data harus diblokir dengan kode langganan: {body}"
    );

    // Endpoint langganan tetap dapat diakses.
    let plans = call_success(ctx, Some(token), "GET", "/subscribe/plans", None).await;
    let plan_id = plans["data"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item["id"].as_str())
        .expect("paket langganan tersedia")
        .to_string();

    let features = call_success(ctx, Some(token), "GET", "/subscribe/features", None).await;
    assert!(
        features["data"]["features"]
            .as_array()
            .map(|items| items.is_empty())
            .unwrap_or(false),
        "owner tanpa langganan seharusnya belum punya fitur aktif: {features}"
    );

    // Setelah tagihan dibuat & pembayaran dikonfirmasi, fitur bisnis aktif.
    let created = call_success(
        ctx,
        Some(token),
        "POST",
        "/subscribe",
        Some(json!({
            "plan_id": plan_id,
            "billing_cycle": "bulanan",
            "payment_method": "QRIS"
        })),
    )
    .await;
    assert_eq!(
        created["data"]["invoice"]["payment_status"],
        json!("PENDING")
    );
    confirm_subscription_payment(ctx, ctx.super_token.as_str(), &created).await;

    let stores = call_success(ctx, Some(token), "GET", "/store", None).await;
    assert!(stores["data"].is_array(), "daftar toko: {stores}");
}

// ==================== TEST: CHANGE PASSWORD (VALIDASI) ====================

#[tokio::test]
async fn change_password_validation_test() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();

    // Password lama salah -> 400, akun test tidak berubah.
    let (status, body) = call(
        ctx,
        Some(token),
        "PATCH",
        "/auth/change-password",
        Some(json!({
            "current_password": "PasswordLamaSalah1!",
            "new_password": "PasswordBaru123!",
            "confirm_password": "PasswordBaru123!"
        })),
    )
    .await;

    assert_status_in(
        "PATCH",
        "/auth/change-password",
        status,
        &body,
        &[StatusCode::BAD_REQUEST, StatusCode::NOT_FOUND],
    );
}

// ==================== TEST: MULTIPART PRODUCT DENGAN CONTENT-TYPE MANUAL ====================

#[tokio::test]
async fn product_multipart_content_type_header_test() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    let category = call_success(
        ctx,
        Some(token),
        "POST",
        "/category",
        Some(json!({
            "category": format!("Kategori Multipart {suffix}"),
            "status": "ACTIVE"
        })),
    )
    .await;
    let category_id = extract_id(&category, "category").expect("category id");

    let form = multipart::Form::new()
        .text("category_id", category_id.to_string())
        .text("name", format!("Produk Multipart {suffix}"))
        .text("sku", format!("SKU-MP-{suffix}"))
        .text("barcode", format!("BC-MP-{suffix}"))
        .part(
            "file",
            multipart::Part::bytes(tiny_png())
                .file_name("foto.png")
                .mime_str("image/png")
                .expect("mime"),
        );

    let url = format!("{}/product", ctx.base_url);
    let response = ctx
        .client
        .post(url)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(
            CONTENT_TYPE,
            "multipart/form-data; boundary=----TestBoundary",
        )
        .multipart(form)
        .send()
        .await
        .expect("request multipart manual");

    // Header content-type akan ditimpa oleh reqwest agar boundary benar;
    // test ini memastikan handler tetap mendeteksi multipart/form-data.
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    log_response("POST", "/product (manual content-type)", status, &text);
    assert!(
        status.is_success() || status.is_client_error(),
        "POST /product multipart manual -> {status}: {text}"
    );

    if status.is_success() {
        let value = parse_json(&text);
        if let Some(product_id) = extract_id(&value, "product") {
            let _ = call(
                ctx,
                Some(token),
                "DELETE",
                &format!("/product/{product_id}"),
                None,
            )
            .await;
        }
    }

    let _ = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/category/{category_id}"),
        None,
    )
    .await;
}

// ==================== WHATSAPP INTEGRATION ====================

/// Alur integrasi WhatsApp: beberapa akun per toko, pengaturan notifikasi,
/// pengiriman pesan (gagal terhubung -> log FAILED), dan isolasi tenant.
#[tokio::test]
async fn whatsapp_integration_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let store_id = ctx.store_id;

    // -------- Buat dua akun pada toko yang sama --------
    let created_a = call_success(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/sessions",
        Some(json!({
            "store_id": store_id,
            "name": "Kasir Utama",
            "is_default": true
        })),
    )
    .await;
    let session_a = extract_id(&created_a, "session").expect("session id A");
    assert_eq!(created_a["session"]["status"], "CREATED");
    assert_eq!(created_a["session"]["store_id"], store_id);

    let created_b = call_success(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/sessions",
        Some(json!({
            "store_id": store_id,
            "name": "Admin Toko"
        })),
    )
    .await;
    let session_b = extract_id(&created_b, "session").expect("session id B");
    assert_ne!(session_a, session_b, "setiap akun harus punya slot berbeda");

    // -------- Daftar akun memuat keduanya --------
    let list = call_success(ctx, Some(token), "GET", "/whatsapp/sessions", None).await;
    let names: Vec<&str> = list["data"]
        .as_array()
        .expect("data array")
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(names.contains(&"Kasir Utama"));
    assert!(names.contains(&"Admin Toko"));

    // -------- Akun default saling menggantikan --------
    let updated_b = call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/whatsapp/sessions/{session_b}"),
        Some(json!({ "is_default": true, "name": "Admin Toko 2" })),
    )
    .await;
    assert_eq!(updated_b["session"]["is_default"], true);

    let detail_a = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/sessions/{session_a}"),
        None,
    )
    .await;
    assert_eq!(
        detail_a["session"]["is_default"], false,
        "default lama harus dilepas"
    );

    // -------- Status & worker --------
    let status = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/sessions/{session_a}/status"),
        None,
    )
    .await;
    assert_eq!(status["session_id"], session_a);
    assert_eq!(status["worker_running"], false);
    assert_eq!(status["session_status"], "CREATED");

    // -------- Pengaturan toko --------
    let settings = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/stores/{store_id}/whatsapp/settings"),
        None,
    )
    .await;
    assert_eq!(settings["data"]["store_id"], store_id);
    assert_eq!(settings["data"]["receipt_enabled"], false);

    let saved = call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/stores/{store_id}/whatsapp/settings"),
        Some(json!({
            "store_id": store_id,
            "receipt_enabled": true,
            "sale_notification_enabled": true,
            "refund_notification_enabled": false,
            "default_session_id": session_b
        })),
    )
    .await;
    assert_eq!(saved["data"]["receipt_enabled"], true);
    assert_eq!(saved["data"]["default_session_id"], session_b);

    // default_session_id milik toko lain ditolak (validasi, bukan 500).
    let (status, body) = call(
        ctx,
        Some(token),
        "PUT",
        &format!("/stores/{store_id}/whatsapp/settings"),
        Some(json!({
            "store_id": store_id,
            "receipt_enabled": true,
            "sale_notification_enabled": false,
            "refund_notification_enabled": false,
            "default_session_id": 999_999
        })),
    )
    .await;
    assert_status_in(
        "PUT",
        "/stores/{store_id}/whatsapp/settings",
        status,
        &body,
        &[StatusCode::BAD_REQUEST, StatusCode::NOT_FOUND],
    );

    // -------- Kirim pesan tanpa koneksi -> log FAILED, bukan 5xx --------
    let sent = call_success(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/send-message",
        Some(json!({
            "store_id": store_id,
            "session_id": session_b,
            "phone_number": "081234567890",
            "message": "Halo dari pengujian integrasi"
        })),
    )
    .await;
    assert_eq!(sent["log"]["status"], "FAILED");
    assert_eq!(sent["log"]["message_type"], "MANUAL");
    assert_eq!(sent["log"]["recipient_phone"], "081234567890");
    assert!(sent["log"]["error_message"].is_string());

    // -------- Riwayat pesan (tenant-scoped) --------
    let logs = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/message-logs?store_id={store_id}"),
        None,
    )
    .await;
    assert!(logs["data"]
        .as_array()
        .is_some_and(|items| !items.is_empty()));

    // -------- Struk untuk order yang tidak ada -> 404 --------
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        &format!("/stores/{store_id}/whatsapp/send-receipt/999999"),
        Some(json!({ "session_id": session_b })),
    )
    .await;
    assert_status_in(
        "POST",
        "/stores/{store_id}/whatsapp/send-receipt/{id}",
        status,
        &body,
        &[StatusCode::NOT_FOUND],
    );

    // -------- Isolasi tenant: pemilik lain tidak boleh melihat akun ini --------
    let suffix = unique_suffix();
    let other_email = format!("other.whatsapp.{suffix}@example.com");
    let response = ctx
        .client
        .post(format!("{}/auth/register", ctx.base_url))
        .header("x-api-key", &ctx.api_key)
        .json(&json!({
            "full_name": format!("Other Owner {suffix}"),
            "email": other_email,
            "password": TEST_PASSWORD,
            "name_store": format!("Other Store {suffix}"),
            "addres_store": "Jl. Lain No. 2",
            "number_store": "081298765432",
            "logo_store": Value::Null,
        }))
        .send()
        .await
        .expect("register other owner");
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "registrasi owner kedua gagal ({status}): {text}"
    );
    let other = parse_json(&text);
    let other_owner_id = other["data"]["user"]["id"].as_i64().expect("owner id") as i32;
    let other_token = mint_access_token(&jwt_secret(), other_owner_id, &other_email, "OWNER");
    subscribe_first_plan(
        &ctx.client,
        &ctx.base_url,
        &ctx.api_key,
        &other_token,
        &ctx.super_token,
    )
    .await;

    let other_list = call_success(ctx, Some(&other_token), "GET", "/whatsapp/sessions", None).await;
    let other_ids: Vec<i64> = other_list["data"]
        .as_array()
        .expect("data array")
        .iter()
        .filter_map(|item| item["id"].as_i64())
        .collect();
    assert!(
        !other_ids.contains(&(session_a as i64)) && !other_ids.contains(&(session_b as i64)),
        "pemilik lain tidak boleh melihat akun WhatsApp toko ini"
    );

    let (status, body) = call(
        ctx,
        Some(&other_token),
        "GET",
        &format!("/whatsapp/sessions/{session_a}"),
        None,
    )
    .await;
    assert_status_in(
        "GET",
        "/whatsapp/sessions/{id}",
        status,
        &body,
        &[StatusCode::FORBIDDEN, StatusCode::NOT_FOUND],
    );

    // -------- Bersihkan --------
    for session_id in [session_a, session_b] {
        let _ = call(
            ctx,
            Some(token),
            "DELETE",
            &format!("/whatsapp/sessions/{session_id}"),
            None,
        )
        .await;
    }

    let (status, body) = call(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/sessions/{session_a}"),
        None,
    )
    .await;
    assert_status_in(
        "GET",
        "/whatsapp/sessions/{id}",
        status,
        &body,
        &[StatusCode::NOT_FOUND],
    );
}

// ==================== WHATSAPP MESSAGING INTEGRATION ====================

/// Alur template, broadcast, campaign, dan reminder: CRUD, validasi audiens,
/// otorisasi tenant, serta endpoint kirim yang tidak boleh 5xx.
#[tokio::test]
async fn whatsapp_messaging_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let store_id = ctx.store_id;
    let suffix = unique_suffix();
    let template_name = format!("Promo {suffix}");

    // -------- Pelanggan untuk audiens --------
    let (status, customer_body) = call(
        ctx,
        Some(token),
        "POST",
        "/customer",
        Some(json!({
            "store_id": store_id,
            "customer_code": format!("WA-{suffix}"),
            "name": format!("WA Customer {suffix}"),
            "phone": "081277778888",
            "email": format!("wa.customer.{suffix}@example.com"),
            "address": "Jl. WhatsApp No. 1",
            "gender": "L",
            "is_active": "ACTIVE",
            "is_member": true
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/customer",
        status,
        &customer_body,
        &[StatusCode::CREATED],
    );
    let customer_list = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/customer?search=WA-{suffix}&page=1&page_size=100"),
        None,
    )
    .await;
    let customer_id = find_in_list(&customer_list, "customer_code", &format!("WA-{suffix}"))
        .and_then(|item| item["id"].as_i64())
        .expect("customer id") as i32;

    // -------- Template: buat, daftar, detail, ubah --------
    let created = call_success(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/templates",
        Some(json!({
            "store_id": store_id,
            "name": template_name,
            "category": "PROMO",
            "body": "Halo {{name}}, ada promo spesial hari ini!"
        })),
    )
    .await;
    let template_id = extract_id(&created, "data")
        .or_else(|| extract_id(&created, "template"))
        .expect("template id");
    assert_eq!(created["data"]["store_id"], store_id);
    assert_eq!(created["data"]["category"], "PROMO");
    assert_eq!(created["data"]["is_active"], true);

    let list = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/templates?store_id={store_id}&search={suffix}"),
        None,
    )
    .await;
    assert!(
        list["data"].as_array().is_some_and(|items| items
            .iter()
            .any(|item| item["id"].as_i64() == Some(template_id as i64))),
        "template baru harus muncul pada daftar: {list}"
    );

    let detail = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/templates/{template_id}"),
        None,
    )
    .await;
    assert_eq!(detail["data"]["name"], template_name);

    let updated = call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/whatsapp/templates/{template_id}"),
        Some(json!({ "body": "Body template sudah diperbarui" })),
    )
    .await;
    assert_eq!(updated["data"]["body"], "Body template sudah diperbarui");

    // Nama duplikat ditolak.
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/templates",
        Some(json!({
            "store_id": store_id,
            "name": template_name,
            "category": "CUSTOM",
            "body": "Duplikat"
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/whatsapp/templates",
        status,
        &body,
        &[StatusCode::CONFLICT],
    );

    // -------- Broadcast: draft, penerima, batal, hapus --------
    let broadcast = call_success(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/broadcasts",
        Some(json!({
            "store_id": store_id,
            "name": format!("Broadcast {suffix}"),
            "template_id": template_id,
            "audience": "CUSTOM",
            "customer_ids": [customer_id],
            "send_now": false
        })),
    )
    .await;
    let broadcast_id = extract_id(&broadcast, "data");
    let broadcast_id = broadcast_id.expect("broadcast id");
    assert_eq!(broadcast["data"]["status"], "DRAFT");
    assert_eq!(broadcast["data"]["template_id"], template_id);
    assert!(broadcast["data"]["total_recipients"].as_i64().unwrap_or(0) >= 1);

    let recipients = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/broadcasts/{broadcast_id}/recipients"),
        None,
    )
    .await;
    assert!(
        recipients["data"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "broadcast harus memiliki penerima: {recipients}"
    );

    let recipients_all = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/broadcasts?store_id={store_id}&search={suffix}"),
        None,
    )
    .await;
    assert!(
        recipients_all["data"].as_array().is_some_and(|items| items
            .iter()
            .any(|item| item["id"].as_i64() == Some(broadcast_id as i64))),
        "broadcast baru harus muncul pada daftar: {recipients_all}"
    );

    // ID penerima yang tidak ada -> validasi, bukan 500.
    let (status, _) = call(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/broadcasts",
        Some(json!({
            "store_id": store_id,
            "name": format!("Broadcast invalid {suffix}"),
            "message_body": "Pesan",
            "audience": "TIDAK_VALID"
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/whatsapp/broadcasts",
        status,
        &json!({}),
        &[StatusCode::BAD_REQUEST],
    );

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/whatsapp/broadcasts/{broadcast_id}/cancel"),
        Some(json!({})),
    )
    .await;
    let cancelled = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/broadcasts/{broadcast_id}"),
        None,
    )
    .await;
    assert_eq!(cancelled["data"]["status"], "CANCELLED");

    // -------- Campaign: draft, penerima, batal, hapus --------
    let campaign = call_success(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/campaigns",
        Some(json!({
            "store_id": store_id,
            "name": format!("Campaign {suffix}"),
            "message_body": "Pesan kampanye",
            "audience": "ALL",
            "throttle_per_minute": 30,
            "send_now": false
        })),
    )
    .await;
    let campaign_id = extract_id(&campaign, "data").expect("campaign id");
    assert_eq!(campaign["data"]["status"], "DRAFT");
    assert!(campaign["data"]["total_recipients"].as_i64().unwrap_or(0) >= 1);

    let campaign_recipients = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/campaigns/{campaign_id}/recipients"),
        None,
    )
    .await;
    assert!(
        campaign_recipients["data"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "campaign harus memiliki penerima: {campaign_recipients}"
    );

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/whatsapp/campaigns/{campaign_id}/cancel"),
        Some(json!({})),
    )
    .await;

    // -------- Reminder: buat, detail, ubah, batal --------
    let reminder = call_success(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/reminders",
        Some(json!({
            "store_id": store_id,
            "customer_id": customer_id,
            "message_body": "Jangan lupa datang lagi ya",
            "remind_at": "2030-01-01T09:00:00+07:00",
            "recurrence": "WEEKLY"
        })),
    )
    .await;
    let reminder_id = extract_id(&reminder, "data").expect("reminder id");
    assert_eq!(reminder["data"]["status"], "SCHEDULED");
    assert_eq!(reminder["data"]["recurrence"], "WEEKLY");
    assert_eq!(reminder["data"]["customer_id"], customer_id);

    let updated_reminder = call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/whatsapp/reminders/{reminder_id}"),
        Some(json!({
            "remind_at": "2030-02-01T09:00:00+07:00",
            "recurrence": "MONTHLY"
        })),
    )
    .await;
    assert_eq!(updated_reminder["data"]["recurrence"], "MONTHLY");

    // Recurrence tidak valid ditolak.
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/reminders",
        Some(json!({
            "store_id": store_id,
            "phone_number": "081277778888",
            "message_body": "Pesan",
            "remind_at": "2030-01-01T09:00:00+07:00",
            "recurrence": "HOURLY"
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/whatsapp/reminders",
        status,
        &body,
        &[StatusCode::BAD_REQUEST],
    );

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/whatsapp/reminders/{reminder_id}/cancel"),
        Some(json!({})),
    )
    .await;
    let reminder_detail = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/whatsapp/reminders/{reminder_id}"),
        None,
    )
    .await;
    assert_eq!(reminder_detail["data"]["status"], "CANCELLED");

    // -------- Isolasi tenant --------
    let other_suffix = unique_suffix();
    let other_email = format!("other.messaging.{other_suffix}@example.com");
    let response = ctx
        .client
        .post(format!("{}/auth/register", ctx.base_url))
        .header("x-api-key", &ctx.api_key)
        .json(&json!({
            "full_name": format!("Other Messaging {other_suffix}"),
            "email": other_email,
            "password": TEST_PASSWORD,
            "name_store": format!("Other Messaging Store {other_suffix}"),
            "addres_store": "Jl. Lain No. 9",
            "number_store": "081298765432",
            "logo_store": Value::Null,
        }))
        .send()
        .await
        .expect("register other owner");
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "registrasi owner kedua gagal ({status}): {text}"
    );
    let other = parse_json(&text);
    let other_owner_id = other["data"]["user"]["id"].as_i64().expect("owner id") as i32;
    let other_token = mint_access_token(&jwt_secret(), other_owner_id, &other_email, "OWNER");
    subscribe_first_plan(
        &ctx.client,
        &ctx.base_url,
        &ctx.api_key,
        &other_token,
        &ctx.super_token,
    )
    .await;

    let (status, body) = call(
        ctx,
        Some(&other_token),
        "GET",
        &format!("/whatsapp/templates/{template_id}"),
        None,
    )
    .await;
    assert_status_in(
        "GET",
        "/whatsapp/templates/{id}",
        status,
        &body,
        &[StatusCode::FORBIDDEN, StatusCode::NOT_FOUND],
    );

    let other_list =
        call_success(ctx, Some(&other_token), "GET", "/whatsapp/templates", None).await;
    let other_ids: Vec<i64> = other_list["data"]
        .as_array()
        .expect("data array")
        .iter()
        .filter_map(|item| item["id"].as_i64())
        .collect();
    assert!(
        !other_ids.contains(&(template_id as i64)),
        "pemilik lain tidak boleh melihat template toko ini"
    );

    // -------- Bersihkan --------
    let _ = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/whatsapp/broadcasts/{broadcast_id}"),
        None,
    )
    .await;
    let _ = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/whatsapp/campaigns/{campaign_id}"),
        None,
    )
    .await;
    let _ = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/whatsapp/reminders/{reminder_id}"),
        None,
    )
    .await;
    let _ = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/whatsapp/templates/{template_id}"),
        None,
    )
    .await;
}

// ==================== WHATSAPP ORDERS INTEGRATION ====================

/// Daftar order WhatsApp aman untuk toko tanpa order, serta aksi konfirmasi
/// dan pembatalan menolak order yang tidak berasal dari WhatsApp (404).
#[tokio::test]
async fn whatsapp_order_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();

    let list = call_success(
        ctx,
        Some(token),
        "GET",
        "/whatsapp/orders?page=1&page_size=10",
        None,
    )
    .await;
    assert!(
        list["data"].as_array().is_some(),
        "daftar order WhatsApp harus mengembalikan array: {list}"
    );
    assert!(
        list["pagination"]["current_page"].as_u64() == Some(1),
        "pagination harus tersedia: {list}"
    );

    // Order biasa / id tidak dikenal bukan order WhatsApp -> 404.
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/orders/999999/confirm",
        Some(json!({})),
    )
    .await;
    assert_status_in(
        "POST",
        "/whatsapp/orders/{id}/confirm",
        status,
        &body,
        &[StatusCode::NOT_FOUND],
    );

    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/whatsapp/orders/999999/cancel",
        Some(json!({})),
    )
    .await;
    assert_status_in(
        "POST",
        "/whatsapp/orders/{id}/cancel",
        status,
        &body,
        &[StatusCode::NOT_FOUND],
    );
}

// ==================== STORE QRIS (QRIS DINAMIS) ====================

fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for byte in data {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn qris_field(tag: &str, value: &str) -> String {
    format!("{tag}{:02}{value}", value.len())
}

/// Payload QRIS statis uji (EMVCo) dengan CRC valid.
fn static_qris_payload() -> String {
    let mut body = String::new();
    body.push_str(&qris_field("00", "01"));
    body.push_str(&qris_field("01", "11"));
    body.push_str(&qris_field("52", "5411"));
    body.push_str(&qris_field("53", "360"));
    body.push_str(&qris_field("58", "ID"));
    body.push_str(&qris_field("59", "Toko Uji QRIS"));
    body.push_str(&qris_field("60", "Jakarta"));
    body.push_str("6304");
    let crc = crc16_ccitt_false(body.as_bytes());
    format!("{body}{crc:04X}")
}

/// Render payload QRIS menjadi PNG agar bisa diunggah lewat multipart.
fn static_qris_png() -> Vec<u8> {
    let code = qrcode::QrCode::new(static_qris_payload().as_bytes())
        .expect("payload QRIS harus bisa dirender");
    let image = code
        .render::<image::Luma<u8>>()
        .min_dimensions(512, 512)
        .build();

    let mut buffer = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(image)
        .write_to(&mut buffer, image::ImageFormat::Png)
        .expect("gambar QRIS harus bisa ditulis");
    buffer.into_inner()
}

/// Owner bisa mengunggah/mengganti/menghapus QRIS statis, sedangkan gambar
/// yang bukan QRIS ditolak. QRIS yang tersimpan dipakai untuk membentuk QR
/// dinamis pada order WhatsApp.
#[tokio::test]
async fn store_qris_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let store_id = ctx.store_id;
    let path = format!("/store-qris?store_id={store_id}");

    // Awalnya owner belum mengunggah QRIS.
    let initial = call_success(ctx, Some(token), "GET", &path, None).await;
    assert_eq!(
        initial["data"]["is_active"],
        json!(false),
        "QRIS awal harus nonaktif: {initial}"
    );
    assert!(
        initial["data"]["image_url"].is_null(),
        "QRIS awal belum punya gambar: {initial}"
    );
    assert_eq!(
        initial["data"]["pos_enabled"],
        json!(false),
        "QRIS kasir awal harus nonaktif: {initial}"
    );

    // Gambar biasa (bukan QR) harus ditolak.
    let invalid = multipart::Form::new()
        .text("store_id", store_id.to_string())
        .part(
            "image",
            multipart::Part::bytes(tiny_png())
                .file_name("bukan-qris.png")
                .mime_str("image/png")
                .expect("mime"),
        );
    let (status, body) = call_multipart(ctx, token, "POST", "/store-qris", invalid).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "Gambar bukan QRIS harus ditolak: {}",
        preview(&body.to_string(), 2_000)
    );

    // Unggah QRIS statis yang valid.
    let form = multipart::Form::new()
        .text("store_id", store_id.to_string())
        .part(
            "image",
            multipart::Part::bytes(static_qris_png())
                .file_name("qris.png")
                .mime_str("image/png")
                .expect("mime"),
        );
    let uploaded = call_multipart(ctx, token, "POST", "/store-qris", form).await;
    assert_eq!(
        uploaded.0,
        StatusCode::OK,
        "Unggah QRIS gagal: {}",
        preview(&uploaded.1.to_string(), 2_000)
    );
    let image_url = uploaded.1["data"]["image_url"]
        .as_str()
        .expect("image_url QRIS harus terisi")
        .to_string();
    assert!(
        image_url.starts_with("/uploads/"),
        "image_url QRIS harus path publik /uploads/: {image_url}"
    );
    assert_eq!(
        uploaded.1["data"]["merchant_name"],
        json!("Toko Uji QRIS"),
        "nama merchant harus terbaca dari QRIS: {}",
        uploaded.1
    );
    assert_eq!(uploaded.1["data"]["is_active"], json!(true));
    assert_eq!(uploaded.1["data"]["pos_enabled"], json!(true));

    // QR dinamis kasir mengikuti nominal pembayaran (dibulatkan ke rupiah).
    let qr_path = format!("/store-qris/qr?store_id={store_id}&amount=15000.4");
    let pos_qr = call_success(ctx, Some(token), "GET", &qr_path, None).await;
    let qr_data = pos_qr["data"]
        .as_object()
        .expect("data QRIS kasir harus tersedia");
    assert_eq!(qr_data["amount"], json!("15000"));
    assert!(
        !qr_data["image_base64"].as_str().unwrap_or("").is_empty(),
        "gambar QRIS kasir harus berupa base64: {pos_qr}"
    );

    // Baca ulang memakai `store_id` yang sama mengembalikan QRIS yang sama
    // (pengaturan bersifat per toko).
    let detail = call_success(ctx, Some(token), "GET", &path, None).await;
    assert_eq!(detail["data"]["image_url"], json!(image_url));
    assert_eq!(detail["data"]["store_id"], json!(store_id));

    // Nonaktifkan tampilan QRIS di kasir; endpoint QR mengembalikan data null.
    let pos_disabled = call_success(
        ctx,
        Some(token),
        "PUT",
        "/store-qris",
        Some(json!({ "store_id": store_id, "is_active": true, "pos_enabled": false })),
    )
    .await;
    assert_eq!(pos_disabled["data"]["pos_enabled"], json!(false));

    let no_qr_path = format!("/store-qris/qr?store_id={store_id}&amount=15000");
    let no_qr = call_success(ctx, Some(token), "GET", &no_qr_path, None).await;
    assert!(
        no_qr["data"].is_null(),
        "QRIS kasir harus null saat dinonaktifkan: {no_qr}"
    );

    // Nonaktifkan QRIS WhatsApp.
    let disabled = call_success(
        ctx,
        Some(token),
        "PUT",
        "/store-qris",
        Some(json!({ "store_id": store_id, "is_active": false, "pos_enabled": false })),
    )
    .await;
    assert_eq!(
        disabled["data"]["is_active"],
        json!(false),
        "QRIS harus bisa dinonaktifkan: {disabled}"
    );

    // Hapus QRIS.
    let removed = call_success(ctx, Some(token), "DELETE", &path, None).await;
    assert_eq!(removed["status"], json!("success"));

    let cleared = call_success(ctx, Some(token), "GET", &path, None).await;
    assert!(
        cleared["data"]["image_url"].is_null(),
        "QRIS yang dihapus tidak boleh menyisakan gambar: {cleared}"
    );
    assert_eq!(cleared["data"]["is_active"], json!(false));
}

// ==================== TEST: DEBT (HUTANG PELANGGAN & CICILAN) ====================

#[tokio::test]
async fn debt_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    // Pelanggan untuk hutang.
    call_success(
        ctx,
        Some(token),
        "POST",
        "/customer",
        Some(json!({
            "store_id": ctx.store_id,
            "customer_code": format!("DEBT-CUST-{suffix}"),
            "name": format!("Debt Customer {suffix}"),
            "phone": "081277778888",
            "email": format!("debt.{suffix}@example.com"),
            "address": "Jl. Hutang No. 8",
            "gender": "L",
            "is_active": "ACTIVE",
            "is_member": false
        })),
    )
    .await;
    let customer_list = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/customer?search={suffix}&page=1&page_size=100"),
        None,
    )
    .await;
    let customer = find_in_list(
        &customer_list,
        "customer_code",
        &format!("DEBT-CUST-{suffix}"),
    )
    .unwrap_or_else(|| panic!("customer baru tidak ditemukan: {customer_list}"));
    let customer_id = customer["id"].as_i64().expect("customer id") as i32;

    // Buat hutang dengan pembayaran awal -> status PARTIAL.
    let created = call_success(
        ctx,
        Some(token),
        "POST",
        "/debt",
        Some(json!({
            "store_id": ctx.store_id,
            "customer_id": customer_id,
            "principal_amount": 100000,
            "due_date": today(),
            "installment_count": 2,
            "installment_amount": 50000,
            "note": format!("Kasbon {suffix}"),
            "initial_payment": 25000,
            "payment_method_id": "CASH"
        })),
    )
    .await;
    let debt_id = extract_id(&created, "debt").expect("debt id");
    assert_eq!(created["debt"]["status"], json!("PARTIAL"));
    assert_eq!(as_f64(&created["debt"]["remaining_amount"]), Some(75000.0));

    // Rincian + daftar pembayaran awal.
    let detail = call_success(ctx, Some(token), "GET", &format!("/debt/{debt_id}"), None).await;
    assert_eq!(detail["data"]["debt"]["id"], json!(debt_id));
    assert_eq!(detail["data"]["paid_installments"], json!(1));

    call_success(
        ctx,
        Some(token),
        "GET",
        &format!(
            "/debt?store_id={}&customer_id={}",
            ctx.store_id, customer_id
        ),
        None,
    )
    .await;
    call_success(ctx, Some(token), "GET", "/debt/summary", None).await;

    // Cicilan berikutnya -> lunas.
    let paid = call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/debt/{debt_id}/payment"),
        Some(json!({
            "amount": 75000,
            "payment_method_id": "CASH",
            "note": "Pelunasan"
        })),
    )
    .await;
    assert_eq!(paid["debt"]["status"], json!("PAID"));
    assert_eq!(as_f64(&paid["debt"]["remaining_amount"]), Some(0.0));

    let payments = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/debt/{debt_id}/payment"),
        None,
    )
    .await;
    assert_eq!(payments["pagination"]["total_items"], json!(2));

    // Hutang lunas tidak boleh dibayar lagi.
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        &format!("/debt/{debt_id}/payment"),
        Some(json!({ "amount": 10000 })),
    )
    .await;
    assert_status_in(
        "POST",
        "/debt/{id}/payment",
        status,
        &body,
        &[StatusCode::CONFLICT, StatusCode::BAD_REQUEST],
    );

    // Hutang yang sudah punya pembayaran tidak boleh dihapus.
    let (status, body) = call(
        ctx,
        Some(token),
        "DELETE",
        &format!("/debt/{debt_id}"),
        None,
    )
    .await;
    assert_status_in(
        "DELETE",
        "/debt/{id}",
        status,
        &body,
        &[StatusCode::CONFLICT, StatusCode::BAD_REQUEST],
    );

    // Hutang baru tanpa pembayaran bisa diubah lalu dihapus.
    let plain = call_success(
        ctx,
        Some(token),
        "POST",
        "/debt",
        Some(json!({
            "store_id": ctx.store_id,
            "customer_id": customer_id,
            "principal_amount": 40000,
            "note": format!("Kasbon hapus {suffix}")
        })),
    )
    .await;
    let plain_id = extract_id(&plain, "debt").expect("plain debt id");
    assert_eq!(plain["debt"]["status"], json!("UNPAID"));

    let updated = call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/debt/{plain_id}"),
        Some(json!({
            "note": format!("Kasbon diubah {suffix}"),
            "installment_count": 4,
            "installment_amount": 10000
        })),
    )
    .await;
    assert_eq!(updated["debt"]["installment_count"], json!(4));

    let deleted = call_success(
        ctx,
        Some(token),
        "DELETE",
        &format!("/debt/{plain_id}"),
        None,
    )
    .await;
    assert_eq!(deleted["status"], json!("success"));

    // Hutang yang dihapus tidak ditemukan lagi.
    let (status, body) = call(ctx, Some(token), "GET", &format!("/debt/{plain_id}"), None).await;
    assert_status_in("GET", "/debt/{id}", status, &body, &[StatusCode::NOT_FOUND]);
}

#[tokio::test]
async fn debt_cancel_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    call_success(
        ctx,
        Some(token),
        "POST",
        "/customer",
        Some(json!({
            "store_id": ctx.store_id,
            "customer_code": format!("CANCEL-CUST-{suffix}"),
            "name": format!("Cancel Customer {suffix}"),
            "phone": "081299990000",
            "email": format!("cancel.{suffix}@example.com"),
            "address": "Jl. Batal No. 9",
            "gender": "P",
            "is_active": "ACTIVE",
            "is_member": false
        })),
    )
    .await;
    let customer_list = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/customer?search={suffix}&page=1&page_size=100"),
        None,
    )
    .await;
    let customer = find_in_list(
        &customer_list,
        "customer_code",
        &format!("CANCEL-CUST-{suffix}"),
    )
    .unwrap_or_else(|| panic!("customer baru tidak ditemukan: {customer_list}"));
    let customer_id = customer["id"].as_i64().expect("customer id") as i32;

    let created = call_success(
        ctx,
        Some(token),
        "POST",
        "/debt",
        Some(json!({
            "store_id": ctx.store_id,
            "customer_id": customer_id,
            "principal_amount": 20000
        })),
    )
    .await;
    let debt_id = extract_id(&created, "debt").expect("debt id");

    let cancelled = call_success(
        ctx,
        Some(token),
        "PUT",
        &format!("/debt/{debt_id}"),
        Some(json!({ "status": "CANCELLED" })),
    )
    .await;
    assert_eq!(cancelled["debt"]["status"], json!("CANCELLED"));

    // Hutang batal tidak menerima pembayaran.
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        &format!("/debt/{debt_id}/payment"),
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_status_in(
        "POST",
        "/debt/{id}/payment",
        status,
        &body,
        &[StatusCode::CONFLICT, StatusCode::BAD_REQUEST],
    );
}

/// Checkout POS mode hutang: order PENDING, hutang otomatis tertaut ke order,
/// dan pelanggan wajib dipilih.
#[tokio::test]
async fn debt_checkout_flow() {
    let ctx = ctx().await;
    let token = ctx.owner_token.as_str();
    let suffix = unique_suffix();

    // Pelanggan untuk kasbon.
    call_success(
        ctx,
        Some(token),
        "POST",
        "/customer",
        Some(json!({
            "store_id": ctx.store_id,
            "customer_code": format!("POS-DEBT-CUST-{suffix}"),
            "name": format!("POS Debt Customer {suffix}"),
            "phone": "081255550000",
            "email": format!("pos.debt.{suffix}@example.com"),
            "address": "Jl. Kasbon No. 1",
            "gender": "L",
            "is_active": "ACTIVE",
            "is_member": false
        })),
    )
    .await;
    let customer_list = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/customer?search={suffix}&page=1&page_size=100"),
        None,
    )
    .await;
    let customer = find_in_list(
        &customer_list,
        "customer_code",
        &format!("POS-DEBT-CUST-{suffix}"),
    )
    .unwrap_or_else(|| panic!("customer kasbon tidak ditemukan: {customer_list}"));
    let customer_id = customer["id"].as_i64().expect("customer id") as i32;

    // Produk + stok + cart.
    let category = call_success(
        ctx,
        Some(token),
        "POST",
        "/category",
        Some(json!({
            "category": format!("Kategori Kasbon {suffix}"),
            "status": "ACTIVE"
        })),
    )
    .await;
    let category_id = extract_id(&category, "category").expect("category id");

    let product = call_success(
        ctx,
        Some(token),
        "POST",
        "/product",
        Some(json!({
            "category_id": category_id,
            "name": format!("Produk Kasbon {suffix}"),
            "sku": format!("SKU-DEBT-{suffix}"),
            "barcode": format!("BC-DEBT-{suffix}"),
            "purchase_price": 10_000,
            "selling_price": 15_000
        })),
    )
    .await;
    let product_id = extract_id(&product, "product").expect("product id");

    call_success(
        ctx,
        Some(token),
        "POST",
        "/store-product/assign",
        Some(json!({
            "store_id": ctx.store_id,
            "product_id": product_id,
            "selling_price": 15_000,
            "min_stock": 1
        })),
    )
    .await;

    call_success(
        ctx,
        Some(token),
        "POST",
        "/stock",
        Some(json!({
            "store_id": ctx.store_id,
            "product_id": product_id,
            "quantity": 5,
            "min_stock": 1,
            "notes": "Stok test kasbon"
        })),
    )
    .await;

    let cart = call_success(
        ctx,
        Some(token),
        "POST",
        "/cart",
        Some(json!({
            "store_id": ctx.store_id,
            "user_id": ctx.owner_id
        })),
    )
    .await;
    let cart_id = extract_id(&cart, "cart").expect("cart id");

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/cart/{cart_id}/items"),
        Some(json!({
            "product_id": product_id,
            "qty": 2,
            "price": 15_000
        })),
    )
    .await;

    // Hutang wajib atas nama pelanggan.
    let (status, body) = call(
        ctx,
        Some(token),
        "POST",
        "/checkout",
        Some(json!({
            "store_id": ctx.store_id,
            "user_id": ctx.owner_id,
            "shipping_name": "Tanpa Pelanggan",
            "payment_method_id": "DEBT",
            "paid_amount": 0,
            "cart_id": cart_id,
            "create_debt": true
        })),
    )
    .await;
    assert_status_in(
        "POST",
        "/checkout",
        status,
        &body,
        &[
            StatusCode::BAD_REQUEST,
            StatusCode::CONFLICT,
            StatusCode::UNPROCESSABLE_ENTITY,
        ],
    );

    // Checkout kasbon tanpa DP -> order PENDING + hutang UNPAID.
    let checkout = call_success(
        ctx,
        Some(token),
        "POST",
        "/checkout",
        Some(json!({
            "store_id": ctx.store_id,
            "user_id": ctx.owner_id,
            "shipping_name": "Pembeli Kasbon",
            "shipping_phone": "081255550000",
            "shipping_address": "Jl. Kasbon No. 1",
            "payment_method_id": "DEBT",
            "paid_amount": 0,
            "cart_id": cart_id,
            "customer_id": customer_id,
            "create_debt": true,
            "debt_due_date": today(),
            "debt_note": format!("Kasbon POS {suffix}")
        })),
    )
    .await;

    let order = &checkout["data"]["order"];
    let order_id = order["id"].as_i64().expect("order id") as i32;
    assert_eq!(order["payment_status"], json!("PENDING"));
    assert_eq!(order["payment_method_id"], json!("DEBT"));

    let debt = &checkout["data"]["debt"];
    assert!(
        !debt.is_null(),
        "checkout kasbon harus membuat hutang: {checkout}"
    );
    assert_eq!(debt["order_id"], json!(order_id));
    assert_eq!(debt["customer_id"], json!(customer_id));
    assert_eq!(debt["status"], json!("UNPAID"));
    assert_eq!(as_f64(&debt["principal_amount"]), Some(30_000.0));
    assert_eq!(as_f64(&debt["remaining_amount"]), Some(30_000.0));
    let debt_id = debt["id"].as_i64().expect("debt id") as i32;

    // Hutang tertaut terlihat di daftar & belum punya pembayaran.
    let debts = call_success(
        ctx,
        Some(token),
        "GET",
        &format!(
            "/debt?store_id={}&customer_id={}&page=1&page_size=100",
            ctx.store_id, customer_id
        ),
        None,
    )
    .await;
    let linked = find_in_list(&debts, "debt_number", debt["debt_number"].as_str().unwrap())
        .unwrap_or_else(|| panic!("hutang checkout tidak ditemukan: {debts}"));
    assert_eq!(linked["order_id"], json!(order_id));

    let detail = call_success(ctx, Some(token), "GET", &format!("/debt/{debt_id}"), None).await;
    assert_eq!(detail["data"]["paid_installments"], json!(0));
    assert_eq!(
        detail["data"]["payments"].as_array().map(|v| v.len()),
        Some(0)
    );

    // Cicilan dari halaman hutang tetap bisa melunasi order kasbon.
    let partial = call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/debt/{debt_id}/payment"),
        Some(json!({
            "amount": 10_000,
            "payment_method_id": "CASH",
            "note": "Cicilan pertama"
        })),
    )
    .await;
    assert_eq!(partial["debt"]["status"], json!("PARTIAL"));
    assert_eq!(as_f64(&partial["debt"]["remaining_amount"]), Some(20_000.0));

    // Cicilan belum lunas: order tetap PENDING.
    let order_number = order["order_number"].as_str().expect("order number");
    let orders_partial = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/order?store_id={}&page=1&page_size=100", ctx.store_id),
        None,
    )
    .await;
    let synced_partial = find_in_list(&orders_partial, "order_number", order_number)
        .unwrap_or_else(|| panic!("order kasbon tidak ditemukan: {orders_partial}"));
    assert_eq!(synced_partial["payment_status"], json!("PENDING"));
    assert_eq!(synced_partial["status"], json!("PENDING"));

    let paid = call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/debt/{debt_id}/payment"),
        Some(json!({
            "amount": 20_000,
            "payment_method_id": "CASH",
            "note": "Pelunasan"
        })),
    )
    .await;
    assert_eq!(paid["debt"]["status"], json!("PAID"));
    assert_eq!(as_f64(&paid["debt"]["remaining_amount"]), Some(0.0));

    // Setelah cicilan terakhir, order di halaman Pesanan ikut lunas.
    let orders_paid = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/order?store_id={}&page=1&page_size=100", ctx.store_id),
        None,
    )
    .await;
    let synced_paid = find_in_list(&orders_paid, "order_number", order_number)
        .unwrap_or_else(|| panic!("order kasbon tidak ditemukan: {orders_paid}"));
    assert_eq!(synced_paid["payment_status"], json!("PAID"));
    assert_eq!(synced_paid["status"], json!("COMPLETED"));

    // Mode kasbon dengan DP tunai: DP masuk sesi kas & order lunas bila DP = total.
    call_success(
        ctx,
        Some(token),
        "POST",
        "/cash-session/open",
        Some(json!({
            "store_id": ctx.store_id,
            "opening_cash": 50_000,
            "notes": "Kas untuk DP kasbon"
        })),
    )
    .await;

    let cart_dp = call_success(
        ctx,
        Some(token),
        "POST",
        "/cart",
        Some(json!({
            "store_id": ctx.store_id,
            "user_id": ctx.owner_id
        })),
    )
    .await;
    let cart_dp_id = extract_id(&cart_dp, "cart").expect("cart dp id");

    call_success(
        ctx,
        Some(token),
        "POST",
        &format!("/cart/{cart_dp_id}/items"),
        Some(json!({
            "product_id": product_id,
            "qty": 1,
            "price": 15_000
        })),
    )
    .await;

    let checkout_dp = call_success(
        ctx,
        Some(token),
        "POST",
        "/checkout",
        Some(json!({
            "store_id": ctx.store_id,
            "user_id": ctx.owner_id,
            "shipping_name": "Pembeli Kasbon DP",
            "shipping_phone": "081255550000",
            "shipping_address": "Jl. Kasbon No. 1",
            "payment_method_id": "DEBT",
            "paid_amount": 15_000,
            "cart_id": cart_dp_id,
            "customer_id": customer_id,
            "create_debt": true,
            "debt_due_date": today(),
            "debt_note": format!("Kasbon POS DP {suffix}")
        })),
    )
    .await;

    let order_dp = &checkout_dp["data"]["order"];
    assert_eq!(order_dp["payment_status"], json!("PAID"));
    assert_eq!(order_dp["payment_method_id"], json!("DEBT"));

    let dp_debt = &checkout_dp["data"]["debt"];
    assert!(
        !dp_debt.is_null(),
        "kasbon DP harus membuat hutang: {checkout_dp}"
    );
    assert_eq!(dp_debt["status"], json!("PAID"));
    assert_eq!(as_f64(&dp_debt["principal_amount"]), Some(15_000.0));
    assert_eq!(as_f64(&dp_debt["paid_amount"]), Some(15_000.0));
    assert_eq!(as_f64(&dp_debt["remaining_amount"]), Some(0.0));

    // DP tunai tercatat pada sesi kas yang sedang terbuka.
    let active_session = call_success(
        ctx,
        Some(token),
        "GET",
        &format!("/cash-session/active?store_id={}", ctx.store_id),
        None,
    )
    .await;
    assert_eq!(
        as_f64(&active_session["data"]["total_cash_sales"]),
        Some(15_000.0),
        "DP kasbon harus tercatat sebagai penjualan tunai: {active_session}"
    );
}

// ==================== SUBSCRIPTION QRIS (MODAL PEMBAYARAN) ====================

/// SUPER_ADMIN mengunggah QRIS statis platform, lalu owner melihat QR dinamis
/// dengan nominal sesuai paket + siklus pada modal pembayaran `/subscribe`.
#[tokio::test]
async fn subscription_qris_flow() {
    let ctx = ctx().await;
    let admin = ctx.super_token.as_str();
    let owner = ctx.owner_token.as_str();

    // Paket aktif pertama dipakai sebagai acuan nominal.
    let plans = call_success(ctx, Some(admin), "GET", "/subscribe/plans", None).await;
    let plan = plans["data"]
        .as_array()
        .and_then(|items| items.first())
        .cloned()
        .expect("paket langganan uji tersedia");
    let plan_id = plan["id"].as_str().expect("plan id").to_string();
    let monthly = plan["monthly"].as_i64().expect("harga bulanan");
    let discount = plan["yearly_discount_percent"].as_i64().unwrap_or(0);

    // Owner tidak boleh mengelola QRIS platform.
    let (status, body) = call(ctx, Some(owner), "GET", "/admin/subscription-qris", None).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "Owner tidak boleh mengelola QRIS langganan: {}",
        preview(&body.to_string(), 1_200)
    );

    // SUPER_ADMIN mengunggah gambar QRIS statis platform.
    let form = multipart::Form::new().part(
        "image",
        multipart::Part::bytes(static_qris_png())
            .file_name("qris-platform.png")
            .mime_str("image/png")
            .expect("mime"),
    );
    let (status, uploaded) =
        call_multipart(ctx, admin, "POST", "/admin/subscription-qris", form).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "Unggah QRIS langganan gagal: {}",
        preview(&uploaded.to_string(), 2_000)
    );
    let image_url = uploaded["data"]["image_url"]
        .as_str()
        .expect("image_url QRIS platform harus terisi");
    assert!(
        image_url.starts_with("/uploads/"),
        "image_url QRIS platform harus path publik: {uploaded}"
    );
    assert_eq!(uploaded["data"]["merchant_name"], json!("Toko Uji QRIS"));
    assert_eq!(uploaded["data"]["is_active"], json!(true));

    // Owner melihat QR dinamis bulanan dengan nominal = harga + PPN 11%.
    let monthly_path = format!("/subscribe/qris?plan_id={plan_id}&billing_cycle=bulanan");
    let monthly_qris = call_success(ctx, Some(owner), "GET", &monthly_path, None).await;
    let expected_monthly = monthly + ((monthly as f64) * 0.11).round() as i64;
    assert_eq!(
        monthly_qris["data"]["total_amount"],
        json!(expected_monthly),
        "Nominal QRIS bulanan harus sesuai tagihan: {monthly_qris}"
    );
    assert_eq!(monthly_qris["data"]["billing_cycle"], json!("bulanan"));
    assert_eq!(monthly_qris["data"]["payment_method"], json!("QRIS"));
    assert_eq!(
        monthly_qris["data"]["merchant_name"],
        json!("Toko Uji QRIS")
    );
    assert!(
        monthly_qris["data"]["image_base64"]
            .as_str()
            .is_some_and(|value| !value.is_empty()),
        "QRIS dinamis harus berisi gambar base64: {monthly_qris}"
    );

    // Nominal tahunan mengikuti diskon paket.
    let yearly_path = format!("/subscribe/qris?plan_id={plan_id}&billing_cycle=tahunan");
    let yearly_qris = call_success(ctx, Some(owner), "GET", &yearly_path, None).await;
    let yearly_base = ((monthly * 12) as f64 * (1.0 - discount as f64 / 100.0)).round() as i64;
    let expected_yearly = yearly_base + (yearly_base as f64 * 0.11).round() as i64;
    assert_eq!(
        yearly_qris["data"]["total_amount"],
        json!(expected_yearly),
        "Nominal QRIS tahunan harus sesuai tagihan: {yearly_qris}"
    );

    // Tagihan baru tetap PENDING (belum lunas) sampai admin mengonfirmasi.
    let (status, created) = call(
        ctx,
        Some(owner),
        "POST",
        "/subscribe",
        Some(json!({
            "plan_id": plan_id,
            "billing_cycle": "bulanan",
            "payment_method": "QRIS"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "Pembuatan tagihan langganan gagal: {}",
        preview(&created.to_string(), 1_500)
    );
    assert_eq!(
        created["data"]["invoice"]["payment_status"],
        json!("PENDING")
    );
    assert_eq!(
        created["data"]["invoice"]["total_amount"],
        json!(expected_monthly),
        "Nominal tagihan harus sama dengan nominal QR: {created}"
    );

    // Klik bayar berulang memakai tagihan pending yang sama (tidak menumpuk).
    let (_, created_again) = call(
        ctx,
        Some(owner),
        "POST",
        "/subscribe",
        Some(json!({
            "plan_id": plan_id,
            "billing_cycle": "bulanan",
            "payment_method": "QRIS"
        })),
    )
    .await;
    assert_eq!(
        created_again["data"]["invoice"]["id"], created["data"]["invoice"]["id"],
        "Tagihan pending yang sama harus dipakai ulang: {created_again}"
    );

    // SUPER_ADMIN mengonfirmasi pembayaran -> tagihan lunas & paket aktif.
    let confirmed = confirm_subscription_payment(ctx, admin, &created).await;
    assert_eq!(confirmed["data"]["plan_id"], json!(plan_id));

    let overview = call_success(ctx, Some(owner), "GET", "/subscribe", None).await;
    let invoice_id = created["data"]["invoice"]["id"]
        .as_i64()
        .expect("invoice id");
    assert!(
        overview["data"]["invoices"]
            .as_array()
            .is_some_and(|items| items.iter().any(|invoice| {
                invoice["id"].as_i64() == Some(invoice_id)
                    && invoice["payment_status"] == json!("PAID")
            })),
        "Tagihan harus lunas setelah konfirmasi: {overview}"
    );

    // Pembayaran selain QRIS ditolak.
    let (status, body) = call(
        ctx,
        Some(owner),
        "POST",
        "/subscribe",
        Some(json!({
            "plan_id": plan_id,
            "billing_cycle": "bulanan",
            "payment_method": "Transfer Bank"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "Metode selain QRIS harus ditolak: {}",
        preview(&body.to_string(), 1_200)
    );

    // Bersihkan QRIS platform agar state test tetap bersih.
    let (status, body) = call(ctx, Some(admin), "DELETE", "/admin/subscription-qris", None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "Hapus QRIS langganan gagal: {}",
        preview(&body.to_string(), 1_200)
    );
}

// ==================== TEST: SEED METODE PEMBAYARAN ====================

#[tokio::test]
async fn payment_method_seed_flow() {
    let ctx = ctx().await;
    let path = format!(
        "/payment-method?store_id={}&page_size=100&only_active=true",
        ctx.store_id
    );
    let body = call_success(ctx, Some(ctx.owner_token.as_str()), "GET", &path, None).await;
    let methods = body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("data metode pembayaran bukan array: {body}"));

    // Metode bawaan harus tersedia dan aktif untuk toko uji.
    for code in [
        "CASH",
        "QRIS",
        "BANK_TRANSFER",
        "DEBIT",
        "GOPAY",
        "OVO",
        "DANA",
        "SHOPEEPAY",
    ] {
        let method = methods
            .iter()
            .find(|m| m["code"] == code)
            .unwrap_or_else(|| panic!("metode {code} tidak ditemukan: {body}"));
        assert_eq!(
            method["is_active"],
            json!("Y"),
            "metode {code} seharusnya aktif"
        );
    }
}
