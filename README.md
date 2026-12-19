# Trixora POS Backend (Rust)

Backend API Point of Sale (POS) multi-tenant berbasis **Rust (Axum 0.8 + SeaORM 2 + PostgreSQL)**, dengan arsitektur berlapis:

``` 
routes/  ->  handlers/  ->  services/  ->  repositories/  ->  entity/ (SeaORM)
```

Semua handler mengembalikan format JSON konsisten (`status`, `message`, `data`) dan terdokumentasi OpenAPI/Swagger di `/swagger-ui/` (`/api-docs/openapi.json`).

--- 

## 1. Ringkasan Teknologi

| Komponen | Teknologi |
|---|---|
| Runtime HTTP | Axum 0.8, Tokio, Tower (limit, CORS, security headers) |
| Database | PostgreSQL via SeaORM 2 (migrasi di crate `migration`) |
| Cache | Redis (`REDIS_URL`): sinkronisasi cache daftar user setelah create/update/delete (TTL 1 jam); utilitas rate limiter sliding/fixed window tersedia di `redis.rs`. Koneksi lazy: server tetap hidup bila Redis mati |
| Autentikasi | JWT (HS256) access token (1 jam) + refresh token (7 hari, rotasi + reuse detection), cookie `auth_token` |
| Password | Argon2id |
| API Key | Header `x-api-key` (atau `Authorization`) |
| Dokumentasi | utoipa + Swagger UI |
| Email | lettre (SMTP) + template Tera |
| Realtime | WebSocket native Axum untuk QR/status sesi WhatsApp |
| Face Recognition | ONNX Runtime (SCRFD `det_10g`, ArcFace `w600k_r50`, SilentFace liveness, Anti-Spoof) |
| WhatsApp | `whatsapp-rust` (SQLite), RabbitMQ (`lapin`) / in-process queue |
| QRIS | Decode/encode EMVCo + CRC16 (rqrr, qrcode) |
| Backup | `pg_dump` (format custom) |
| Logging | tracing + file harian (`src/storage/logs/app.log`) + webhook Discord untuk level ERROR |

Server default berjalan di `http://0.0.0.0:3030`.

---

## 2. Arsitektur Keamanan & Multi-Tenant

### 2.1 Tiga lapis pengamanan request

1. **API Key (public routes)** — middleware `api_key_middleware` di `routes/app.rs` untuk rute publik. Menerima key dari:
   - `PUBLIC_API_KEY` (env) — untuk frontend publik, atau
   - tabel `api_keys` (status harus aktif `Y`).
   Header yang diterima: `x-api-key` (utama), fallback `Authorization: <key>` atau `Authorization: Bearer <key>`.
2. **JWT Guard (`middlewares::guards::guard`)** — semua rute "guarded":
   - Token diambil dari `Authorization: Bearer <token>` atau cookie `auth_token`.
   - Refresh token ditolak sebagai access token.
   - User dicari di tabel `users` berdasarkan email dari claim (harus masih ada).
   - **Subscription gate**: untuk non-GET/HEAD, user (kecuali SUPER_ADMIN) harus punya langganan aktif pada minimal satu owner yang dapat diakses. Tanpa langganan aktif, akses menjadi **read-only** (GET/HEAD tetap dilayani). Rute yang dikecualikan: `/api/web/subscribe`, `/api/web/admin`, `/api/web/super-admin`, `/api/web/auth`, `/api/web/user`, `/api/web/apikey`, `/api/web/notification`, `/api/web/complaint`.
3. **Role Guard (`middlewares::role::role_guard(allowed_roles)`)** — per-route / per-group. `SUPER_ADMIN` bypass semua role guard. Role dibandingkan case-insensitive terhadap 5 role resmi.

### 2.2 Lima role aplikasi (`src/auth.rs`)

| Role | Cakupan |
|---|---|
| `SUPER_ADMIN` | Pemilik platform, akses lintas tenant, bypass role guard & subscription gate |
| `OWNER` | Pemilik toko, hanya toko dengan `stores.owner_id = id` miliknya |
| `MANAGER` | Manajer toko; toko tempat ia ditempatkan (penempatan aktif `store_employees`, fallback `employees.store_id`) |
| `CASHIER` | Kasir; hanya toko penempatan + transaksi/cart/retur miliknya sendiri |
| `EMPLOYEE` | Karyawan non-kasir, akses terbatas di toko penempatan |

Alias lama yang dikenali: `CHASIER`, `KASIR` → `CASHIER`. Role tak dikenal ditolak (403 saat login / unauthorized).

### 2.3 Tenant Scope (`src/services/scope.rs`)

Semua kepemilikan data diturunkan dari `AuthUser` (token), **bukan** dari payload/query:

- `accessible_store_scope` / `resolve_store_scope` — daftar toko yang boleh diakses; jika `store_id` diminta di luar scope → 403 `StoreForbidden`.
- `operational_store_scope` — untuk transfer stok: `MANAGER` mendapat **seluruh toko milik owner** yang sama, bukan hanya toko penempatannya.
- `accessible_owner_ids` — lingkup owner untuk master data (produk, kategori): karyawan mengikuti owner toko tempatnya bekerja.
- `can_view_all_store_data()` — true untuk `SUPER_ADMIN`/`OWNER`/`MANAGER`; false untuk `CASHIER`/`EMPLOYEE` (dibatasi ke data/transaksi miliknya).

### 2.4 Proteksi lain

- **Security headers** pada semua router (`security_headers()`): HSTS, CSP, X-Frame-Options DENY, nosniff, no-referrer, Permissions-Policy, COOP, cache-control no-store.
- **CORS** dari env `CORS_ALLOWED_ORIGINS` (default `http://localhost:5173`), `allow_credentials(true)`, allow header `Content-Type`, `Authorization`, `x-api-key`.
- **Pembatasan konkurensi** (`ConcurrencyLimitLayer`, bukan rate limit per-IP): per grup route (mis. auth 60, register 60, email 60, email verification 30, password reset 30, change-password 10, apikey 60, notifikasi 30, dashboard/report 60, WhatsApp read 60/manage 20/send 20, messaging 60/20, QRIS 20, super-admin 30) → 429 `Rate limit exceeded` (cart mengembalikan 503 `Server is busy`). Helper rate limiter Redis (`check_rate_limit` sliding/fixed) tersedia di `redis.rs`.
- **Validasi input** dengan `validator` (derive) dan validasi bisnis di service.
- **Static file serving** dari folder `public/` (fallback service) dan `/uploads/` untuk gambar produk/QRIS.
- Path aset di-resolve otomatis via `config::paths` (env `APP_BASE_DIR`, cwd, folder binary, `CARGO_MANIFEST_DIR`).

---

## 3. Autentikasi & Manajemen Akun

### 3.1 Registrasi & Verifikasi Email
- `POST /api/web/auth/register` — daftar user + toko secara atomik (role OWNER, status `PENDING`). Mengirim notifikasi ke SUPER_ADMIN dan notifikasi sambutan ke user (best-effort). Tidak bisa daftar dengan email yang sudah ada (409).
- `POST /api/web/auth/verify-email` — verifikasi token email (disimpan sebagai **SHA-256 hash**, berlaku 24 jam, single-use, klaim atomik). Mengaktifkan akun.
- `POST /api/web/auth/resend-verification` — kirim ulang tautan; respons generik anti enumerasi (tidak membocorkan apakah email terdaftar).

### 3.2 Login Dua Langkah (2FA OTP)
1. `POST /api/web/auth/login` — verifikasi email + password (Argon2 di `spawn_blocking`), cek status akun (`PENDING` = email belum diverifikasi, `inactive` = akun nonaktif). Membuat **challenge OTP** (tidak langsung menerbitkan token).
2. `POST /api/web/auth/verify-otp` — tukar `challenge_id` + kode OTP (6 digit) dengan sesi. OTP:
   - dikirim via email, hanya disimpan sebagai hash (SHA-256 dari `challenge_id + otp`),
   - berlaku 5 menit, single-use (klaim atomik),
   - maksimum 5 percobaan salah,
   - cooldown kirim ulang 60 detik.
3. `POST /api/web/auth/resend-otp` — kirim ulang OTP untuk challenge aktif (dengan cooldown).
4. `POST /api/web/auth/logout` — mencabut refresh token (`used = 2`, tanpa leeway).

### 3.3 Token & Refresh
- Access token JWT 1 jam; refresh token 7 hari. Keduanya memuat `id`, `email`, `role`, `is_refresh`.
- Refresh token disimpan dalam DB (hash) dengan status `used`: `0` aktif, `1` sudah dirotasi, `2` dicabut.
- `POST /api/web/auth/refresh-token` — rotasi atomik (`WHERE used = 0`), leeway 10 detik untuk race dua tab, dan **reuse detection**: token lama yang dipakai di luar leeway mencabut **semua sesi** user (anti token theft).
- `PATCH /api/web/auth/change-password` — ubah password user yang sedang login (rate limit 10).
- `POST /api/web/auth/forgot-password` & `POST /api/web/auth/reset-password` — reset password via token email (hash, single-use, invalidasi token lain).

### 3.4 API Key, User, Email
- CRUD `/api/web/apikey` (khusus OWNER; `GET`, `POST`, `PUT /{id}`, `DELETE /{id}`).
- CRUD `/api/web/user` (`GET`, `POST`, `PUT /{id}`, `DELETE /{id}`, OWNER/MANAGER) dengan pembatasan user yang terlihat (`visible_user_ids`).
- `POST /api/web/email` — kirim email via SMTP dengan template Tera `email.html` (rate-limited, public with API key).

---

## 4. Multi-Toko, Karyawan & Presensi

### 4.1 Toko
- `GET /api/web/store` — semua role toko (dipakai header/dropdown toko).
- `POST /api/web/store`, `PUT /api/web/store/{id}`, `DELETE /api/web/store/{id}` — OWNER/MANAGER, dengan scope tenant.
- Pengaturan toko `GET|PUT /api/web/store-setting`: pajak (`tax_enabled`, `tax_rate`), service charge, ukuran kertas (`paper_size`), footer struk, logo, alert stok rendah (`low_stock_limit`), laporan harian, bunyi order baru. Baca OWNER/MANAGER/CASHIER; ubah khusus OWNER.

### 4.2 Karyawan
- `GET /api/web/employee` (baca termasuk CASHIER), `GET /{id}`, `POST`, `PUT /{id}`, `DELETE /{id}`, `PUT /api/web/employee/{employee_id}/store/{store_id}` — penempatan karyawan ke toko (OWNER/MANAGER).
- Role karyawan yang boleh diberikan: `MANAGER`, `CASHIER`, `EMPLOYEE` (OWNER/SUPER_ADMIN tidak bisa).
- Kode & email karyawan unik; penempatan aktif di tabel `store_employees` menjadi sumber scope akses.

### 4.3 Presensi
- `GET /api/web/attendance`, `POST /api/web/attendance`, `POST /api/web/attendance/check-in`, `POST /api/web/attendance/check-out`, `PUT /{id}`, `DELETE /{id}`.
- Status: `PRESENT`, `LATE` (alias `TERLAMBAT`), `PERMISSION`, `SICK`, `ABSENT`.
- Check-in/check-out berdasarkan tanggal lokal (`Local::now()`); tidak bisa check-out dua kali (`ALREADY_CHECKED_OUT`).
- Selain OWNER/SUPER_ADMIN, data presensi dibatasi ke milik sendiri; manajemen presensi (create/update/delete) untuk OWNER/MANAGER/CASHIER.

---

## 5. Master Data Produk & Kategori

### 5.1 Kategori (master milik owner)
- `GET /api/web/category`, `GET /{id}`, `POST`, `PUT /{id}`, `DELETE /{id}` (baca OWNER/MANAGER/CASHIER, tulis hanya OWNER).
- Mendukung hierarki parent/child (`has_children`, `is_descendant`) dan proteksi hapus bila masih punya produk/child.

### 5.2 Produk (master milik owner)
- `GET /api/web/product`, `GET /{id}`, `POST`, `PUT /{id}`, `DELETE /{id}` (baca OWNER/MANAGER/CASHIER, tulis hanya OWNER).
- Create/update mendukung **upload gambar produk** (multipart, max 5 MB, kompres/resize JPEG/PNG, disimpan di `public/uploads`, URL `/uploads/...`).
- Validasi: kategori harus milik owner yang sama; gambar baru diproses setelah validasi bisnis; file lama dihapus setelah update DB berhasil; produk dengan stock movement tidak bisa dihapus.
- Barcode/SKU dan harga jual tersedia di master; harga efektif per toko bisa di-override di `store_products`.

### 5.3 Produk per Toko (`store_products`)
- `GET /api/web/store-product`, `POST /api/web/store-product/assign`, `POST /api/web/store-product/assign/bulk`, `PUT /api/web/store-product/{id}` (hapus/unassign lewat `DELETE /api/web/store-product/{id}` di handler/service).
- Assign produk ke toko (OWNER semua toko miliknya, MANAGER toko penempatan), harga jual khusus toko, `min_stock`, status aktif.
- Produk hanya bisa dijual di toko yang memiliki assignment aktif (`is_active`).

### 5.4 Stok
- `GET /api/web/stock`, `POST /api/web/stock/reduce`, `POST /api/web/stock/adjust` (opname), `PUT /api/web/stock/min`, `GET /api/web/stock/movements` (OWNER/MANAGER).
- Penambahan stok (`add_stock`) otomatis mengaktifkan assignment produk yang belum ada/nonaktif untuk OWNER/MANAGER; di tingkat service, CASHIER/EMPLOYEE tetap harus memakai assignment yang sudah ada (route stok sendiri hanya untuk OWNER/MANAGER).
- Alasan pengurangan stok: `SALE`, `DAMAGED`, `EXPIRED`, `LOST`.
- Setiap perubahan tercatat di `stock_movements` dengan reference type (`INITIAL_STOCK`, `PURCHASE`, `SALE`, `ADJUSTMENT`, transfer, retur, dll).

### 5.5 Transfer Stok Antar Toko
- `GET /api/web/stock-transfers`, `GET /{id}`, `POST /{id}/send`, `POST /{id}/receive`, `POST /{id}/cancel` (OWNER/MANAGER).
- Alur status: `PENDING` → `IN_TRANSIT` (send) → `RECEIVED` (receive) atau `CANCELLED`.
- Validasi: toko asal ≠ tujuan, keduanya dalam lingkup owner yang sama (MANAGER memakai `operational_store_scope`), produk milik toko asal.
- Receive mendukung qty diterima parsial; mencegah overflow (`Received quantity exceeds sent quantity`) dan mencatat movement.

### 5.6 Supplier
- `GET /api/web/supplier`, `GET /api/web/supplier/summary`, `GET|PUT|DELETE /api/web/supplier/{id}`, `POST /api/web/supplier` (baca OWNER/MANAGER/CASHIER; tulis OWNER/MANAGER).
- Kode supplier unik per owner, `payment_term_days` tervalidasi, audit log, ringkasan jumlah supplier.

---

## 6. Pelanggan, Member & Loyalitas

### 6.1 Pelanggan
- `GET /api/web/customer`, `POST`, `GET /{id}`, `PUT /{id}`, `DELETE /{id}` — dengan scope owner.

### 6.2 Loyalitas & Member
- Pengaturan loyalty milik owner (`owner_loyalty_settings`): `loyalty_enabled`, `earn_rate` (rasio rupiah per poin, maks tertentu), `redeem_value` (nilai rupiah per poin, maks tertentu), `min_redeem`, `expiry_days`.
- Member adalah pelanggan dengan `is_member`, `membership_number` unik, `points`, `membership_tier_id`. Member berlaku **lintas toko milik owner yang sama**.
- Endpoint:
  - `GET /api/web/loyalty/members`, `/members/summary`, `/members/{id}`, `POST /members`, `PUT /members/{id}`, `POST /members/{id}/adjust-points`
  - `GET /api/web/loyalty/members/{id}/checkout-info` — ringkasan untuk halaman checkout POS (estimasi earn, max redeem, alasan blokir redeem)
  - `GET /api/web/loyalty/points` — riwayat poin
  - `GET /api/web/loyalty/settings` (OWNER), `GET /api/web/loyalty/audit-logs` (OWNER/MANAGER)
- Mutasi poin dicatat di ledger `loyalty_points` dengan arah credit/debit, tipe (earn/redeem/adjustment), reference, order, snapshot. Semua mutasi & perubahan member masuk audit log (`audit_logs`, modul `LOYALTY`).
- Aturan: adjustment harus bilangan bulat, tidak boleh 0; delete member gagal jika masih ada saldo poin atau riwayat poin (nonaktifkan saja); membership number duplikat → 409.
- Tier default dibuat otomatis (`ensure_defaults`); tier berdasarkan poin (`resolve_owner_tier_by_points`) atau manual (`membership_tier_id` opsional).

### 6.3 Membership Tier
- `GET /api/web/membership-tier`, `GET /{id}`, `POST`, `PUT /{id}`, `DELETE /{id}`, `PATCH /{id}/active` (baca OWNER/MANAGER/CASHIER, kelola OWNER/MANAGER).
- Nama tier unik per owner; tier nonaktif tidak bisa dipakai member.

---

## 7. Transaksi POS (Cart, Checkout, Order)

### 7.1 Cart
- Endpoint: `POST|GET /api/web/cart`, `GET|DELETE /api/web/cart/{id}`, `POST|DELETE /api/web/cart/{id}/items`, `PUT|DELETE /api/web/cart/{id}/items/{item_id}`.
- Cart selalu milik pemanggil (`auth.id`), bukan `user_id` dari body. CASHIER hanya boleh membuka cart miliknya; EMPLOYEE tidak termasuk role pada route cart.
- Harga item diambil dari harga jual toko (`store_products.selling_price`) fallback harga master; produk harus ter-assign dan harga jual harus ada; produk duplikat di cart menambah qty dan refresh harga; total qty & total price dihitung.

### 7.2 Checkout (`POST /api/web/checkout`)
Seluruh proses dalam **satu transaksi database**:
1. Validasi payload (wajib `cart_id`); `user_id` payload diabaikan — kasir dari token; scope toko dari token.
2. Cart harus milik kasir dan berada di toko yang diminta; cart tidak boleh kosong.
3. Validasi produk: assignment aktif, stok cukup (lock baris assignment), kurangi stok, snapshot nama & harga ke `order_items`.
4. **Diskon**:
   - Diskon aturan toko (`discount_id`) dengan cakupan `ORDER`, `PRODUCT` (butuh `product_id`), atau `GROUP` (grup berisi item PRODUCT/CATEGORY). Diskon PRODUCT/GROUP dipotong per baris; ORDER dipotong dari total. Validasi aktif, periode mulai/berakhir, `min_purchase`, `max_discount` (cap untuk persentase), `max_discount` untuk FIXED/NOMINAL; perhitungan dilakukan di server.
   - Diskon manual `discount` (tidak boleh negatif dan tidak melebihi subtotal).
5. **Member & Tier discount**: member (tier berdasarkan poin atau manual) mendapat potongan persen (`membership_tiers.discount_percent`) dari `subtotal - discount`, dibatasi agar total tidak negatif.
6. **Redeem poin**: `use_all_points` atau `points_to_redeem`; hanya untuk member aktif dengan loyalty aktif; validasi `min_redeem` dan saldo; konversi `points * redeem_value` dibatasi agar total tidak negatif (auto kurangi poin bila nominal melebihi total); potongan disimpan di `redeem_discount`.
7. **Pembayaran**:
   - `payment_method_id` (case-insensitive) atau `create_debt` → mode hutang/kasbon (`DEBT`).
   - Mode hutang: wajib `customer_id`, `paid_amount` diperlakukan sebagai DP (≤ total), periode cicilan wajib ≥ 1 dan nominal per cicilan > 0 (jika diisi). Sisa tagihan dibuat dokumen `debts` + `debt_payments` (transaksi yang sama).
   - Mode tunai (`CASH`): `paid_amount` harus ≥ total; `change_amount = paid - total`; status pembayaran `PAID`, selain itu `PENDING`.
   - Mode non-tunai lain: tercatat sebagai `payments`.
   - Status order: `COMPLETED` bila lunas, selain itu `PENDING`.
8. **Poin earned**: dihitung dari rasio `earn_rate` owner setelah redeem (jika member aktif & loyalty aktif), tercatat di ledger, saldo pelanggan diperbarui.
9. Generate nomor order, insert `orders` (dengan `user_id` = kasir token, snapshot diskon/tier/poin), `order_items`, `payments`, `debts`, `stock_movements`, catat transaksi kas ke sesi kas terbuka (`CASH_SALE`).
- Respons: `CheckoutDetail` berisi `order`, `items`, `payment`, dan `debt` (opsional).

### 7.3 Order
- `GET /api/web/order` dengan query params & pagination; OWNER/MANAGER/SUPER_ADMIN melihat semua transaksi tokonya, CASHIER hanya transaksi miliknya (`user_id = auth.id`). Route order hanya dibuka untuk OWNER/MANAGER/CASHIER (EMPLOYEE tidak).

---

## 8. Diskon

- CRUD diskon per toko: `GET /api/web/discount`, `GET /{id}`, `POST`, `PUT /{id}`, `DELETE /{id}`, `PATCH /{id}/active` (baca OWNER/MANAGER/CASHIER, kelola OWNER/MANAGER).
- Tipe: `PERCENTAGE` (alias PERCENT, ≤ 100), `FIXED` (alias NOMINAL).
- Cakupan: `ORDER`, `PRODUCT`, `GROUP`; grup berisi item `PRODUCT` (product_id) atau `CATEGORY` (category_id).
- Validasi: nilai > 0, min purchase ≥ 0, max discount > 0, `end_date` ≥ `start_date`.
- Diskon kedaluwarsa otomatis dinonaktifkan saat list (`deactivate_expired`) dan tidak bisa diaktifkan kembali bila periode sudah lewat.

---

## 9. Hutang (Kasbon) & Cicilan

- `GET /api/web/debt`, `GET /api/web/debt/summary`, `GET /{id}`, `GET /{id}/payment`, `POST /api/web/debt`, `PUT /{id}`, `POST /{id}/payment` (baca CASHIER+; kelola OWNER/MANAGER).
- Status: `UNPAID`, `PARTIAL`, `PAID`; `is_overdue` bila due date sudah lewat dan status belum lunas.
- Pencatatan pembayaran cicilan (`record_payment`) mengurangi sisa, memperbarui status, dan mencatat `debt_payments`.
- Hutang bisa dibuat manual atau otomatis dari checkout mode hutang.

---

## 10. Retur & Refund Penjualan

- Endpoint: `GET|POST /api/web/returns`, `GET /api/web/returns/invoice/{invoice_number}`, `GET /{id}`, `POST /{id}/approve`, `POST /{id}/reject`, `GET /api/web/audit-logs`.
- Alur status: `PENDING` → `APPROVED` / `REJECTED`.
- **Create**: validasi `invoice_number` ada & bisa diakses (kasir hanya invoice miliknya), `reason` wajib, setiap item wajib `condition` salah satu `RESTOCK`, `QUARANTINE`, `DAMAGED`; qty retur melampaui sisa qty invoice ditolak; invoice `CANCELLED` tidak bisa diretur. Stok dan kas **belum berubah** sampai disetujui.
- **Approve** (OWNER/MANAGER/SUPER_ADMIN): refund amount default = total retur, tidak boleh negatif/melebihi total; metode refund dari payload (fallback metode pembayaran invoice, fallback CASH); `RESTOCK` mengembalikan stok (produk harus ter-assign ke toko), kondisi lain tidak; ref/refund dicatat sebagai `stock_movements` + transaksi kas `REFUND` di sesi kas; poin yang diredeem dikembalikan proporsional; audit log append-only (`module = RETURN`).
- **Reject**: wajib alasan penolakan.
- Audit logs retur dibatasi scope toko (OWNER/MANAGER).

---

## 11. Kas / Cash Management & Shift Kasir

- **Cash register** (`GET /api/web/cash-register`) per toko.
- **Sesi kas**: `GET /api/web/cash-session`, `POST /api/web/cash-session/open`, `GET /api/web/cash-session/active`, `GET /{id}`, `POST /{id}/close`, `GET /{id}/report`.
  - Open: `opening_cash` ≥ 0; hanya satu sesi OPEN per kasir/toko (`find_open_session`).
  - Close: hanya sesi OPEN; hitung `expected_cash = opening_cash + cash_sales + cash_in - cash_out - expense - refund`, `actual_cash`, `cash_difference = actual - expected`.
  - Sesi tertutup tidak bisa menerima transaksi baru.
- **Transaksi kas**: `GET|POST /api/web/cash-transaction` (tipe `CASH_SALE`, `REFUND`, dll) dan laporan `GET /api/web/cash-report` (per toko/rentang waktu). CASHIER hanya melihat sesi/transaksi miliknya.
- Checkout otomatis menuntut sesi kas terbuka (`Open cash session required`) dan mencatat penjualan/refund ke kas.

---

## 12. Pengeluaran Toko (Store Expense)

- `GET|POST /api/web/store-expense`, `GET /api/web/store-expense/summary`, `GET|PUT|DELETE /api/web/store-expense/{id}` (OWNER/MANAGER).
- Setiap pengeluaran tertaut ke sesi kas sehingga memengaruhi `expected_cash` sesi.

---

## 13. Metode Pembayaran

- `GET /api/web/payment-method`, `PATCH /api/web/payment-method/{id}` (lihat/atur status per toko; semua role toko, scope toko).
- Status aktif **per toko** (`store_payment_methods`); metode default fallback global. Metode `CASH`/`DEBT` punya perilaku khusus di checkout.

---

## 14. Laporan & Dashboard

### 14.1 Dashboard (OWNER/MANAGER)
- `GET /api/web/dashboard/summary` — ringkasan penjualan/transaksi dengan perbandingan periode sebelumnya (persentase pertumbuhan).
- `GET /api/web/dashboard/store-performance` — performa per toko (bisa difilter satu toko).
- `GET /api/web/dashboard/sales-trend` — tren penjualan harian, default 7 hari terakhir, maks 366 hari, zona waktu WIB (UTC+7).

### 14.2 Laporan Toko (OWNER/MANAGER)
- `GET /api/web/report` — laporan penjualan dengan filter rentang tanggal & toko.
- `GET /api/web/report/transactions` — daftar transaksi untuk laporan.

### 14.3 Laporan Owner (OWNER)
- `GET /api/web/owner-report` — konsolidasi seluruh toko milik owner (default 7 hari, maks 366 hari).
- `GET /api/web/owner-report/inventory-valuation` — valuasi nilai persediaan.

---

## 15. QRIS Dinamis (EMVCo)

- **QRIS per toko**: `GET /api/web/store-qris`, `POST /api/web/store-qris` (upload gambar statis), `PUT /api/web/store-qris` (toggle `is_active`, `pos_enabled`), `DELETE /api/web/store-qris` — khusus OWNER (SUPER_ADMIN bypass). Upload gambar QRIS statis ≤ 5 MB, di-decode (rqrr) menjadi payload EMVCo, divalidasi (`validate_static`: struktur TLV, negara Indonesia, CRC16 CCITT-FALSE benar), nama merchant (tag 59) disimpan.
- **QR POS kasir**: `GET /api/web/store-qris/qr?store_id=&amount=` (OWNER/MANAGER/CASHIER) — membuat QR dinamis: nominal disisipkan ke tag `54`, tag `01` diubah menjadi `12` (dynamic), CRC tag `63` dihitung ulang, di-render PNG dan dikembalikan sebagai base64. Hanya bila `pos_enabled` & `is_active`.
- **QRIS platform langganan**: `GET|POST|PUT|DELETE /api/web/admin/subscription-qris` (SUPER_ADMIN, upload gambar statis platform ≤ 5 MB) dan `GET /api/web/subscribe/qris?plan_id=&billing_cycle=` — QR dinamis dengan nominal harga paket + PPN untuk pembayaran langganan.

---

## 16. Langganan, Fitur & Paket (SaaS)

### 16.1 Alur langganan owner
- `GET /api/web/subscribe/plans` — daftar paket.
- `GET /api/web/subscribe` — paket aktif & riwayat tagihan owner (`owner_scope`).
- `GET /api/web/subscribe/qris` — preview QRIS dinamis nominal tagihan.
- `POST /api/web/subscribe` — pilih paket (`plan_id`, `billing_cycle` monthly/yearly; hanya QRIS). Selalu membuat/menggunakan kembali **tagihan `PENDING`** (bila tagihan pending dengan paket & siklus sama sudah ada, nominalnya diperbarui), dan paket baru aktif setelah pembayaran dikonfirmasi SUPER_ADMIN. Masa aktif dihitung dari waktu konfirmasi. Notifikasi ke SUPER_ADMIN & owner (best-effort).
- `GET /api/web/subscribe/features` — fitur aktif sesuai paket (OWNER/MANAGER).

### 16.2 Pengelolaan SUPER_ADMIN
- Paket: `GET /api/web/admin/subscription-plans`, `POST`, `PUT /api/web/admin/subscription-plans/{id}`, `DELETE /{id}` (deaktivasi). Kode paket dinormalisasi (huruf kecil, alfanumerik/`_`/`-`) dan unik.
- Konfirmasi pembayaran: `PATCH /api/web/super-admin/subscriptions/{id}/confirm` — mengaktifkan paket, menghitung ulang masa aktif dari waktu konfirmasi, notifikasi ke owner.
- Katalog fitur: `GET /api/web/admin/features`, `POST`, `PUT /{id}`, `DELETE /{id}`; pemetaan fitur↔paket: `GET|PUT /api/web/admin/subscription-plans/{id}/features`. Semua khusus SUPER_ADMIN (role_guard + verifikasi ulang di handler).

---

## 17. Fitur Platform (SUPER_ADMIN)

Prefix `/api/web/super-admin/*`, khusus `SUPER_ADMIN`:

- `GET /summary` — total pendaftar, pending, total toko, langganan aktif, total pendapatan, daftar pendaftar/toko terbaru.
- `GET /registrants`, `GET /stores`, `GET /subscribers` — daftar dengan pagination & pencarian (maks 100 per halaman).
- `GET /transactions` — ringkasan transaksi global seluruh toko.
- `GET /system-monitoring` — status server (uptime & version), database (query check), Redis (ping + latency), pemindaian log `src/storage/logs/app.log*` untuk jumlah error hari ini dan 20 error terakhir.
- `GET|PATCH /complaints`, `/complaints/{id}` — semua tiket pengaduan lintas tenant & tanggapan/status/prioritas.
- `POST /notifications/broadcast` — notifikasi broadcast ke semua user aktif atau role tertentu (audience allowed: `ALL`/`OWNER`/`MANAGER`/`CASHIER`/`EMPLOYEE`/`SUPER_ADMIN`); link wajib path internal `/...` (anti open-redirect).
- Backup database: `GET /database-backups`, `GET /database-backups/{file_name}` (unduh), create/delete via service — memakai `pg_dump` format custom, timeout 15 menit, lock agar tidak ada backup bersamaan, file di `DATABASE_BACKUP_DIR` (default `./storage/backups/database`), nama file disanitasi, `PG_DUMP_BIN` dicari di env/PATH/instalasi PostgreSQL Windows.

---

## 18. Notifikasi

- `GET /api/web/notifications`, `GET /notifications/unread-count`, `POST /notifications/read-all`, `PATCH /notifications/{id}/read` — setiap user hanya melihat & menandai notifikasi miliknya sendiri (`notifications.user_id = auth.id`).
- Notifikasi per user (best-effort hook): saat registrasi (sambutan + notifikasi ke SUPER_ADMIN), langganan (tagihan baru/konfirmasi), pengaduan (tiket baru ke SUPER_ADMIN & balasan ke pelapor), dll.
- Broadcast dari SUPER_ADMIN bisa menyasar `ALL` atau role tertentu, tersimpan untuk setiap penerima.

---

## 19. Pengaduan (Complaint)

- `GET|POST /api/web/complaints` (riwayat tiket milik user sendiri + buat tiket baru, untuk OWNER/MANAGER/CASHIER).
- Validasi: subjek 3–200 karakter, kategori `TECHNICAL|BILLING|FEATURE|OTHER`, deskripsi 10–5000 karakter, prioritas `LOW|MEDIUM|HIGH` (default MEDIUM), status `OPEN|IN_PROGRESS|RESOLVED|CLOSED`.
- Nomor tiket unik format `TKT-YYYYMMDD-XXXXXX`; toko yang dipilih harus dalam scope user; notifikasi ke SUPER_ADMIN; balasan admin (admin_response ≤ 5000 karakter) memicu notifikasi ke pelapor.

---

## 20. Face Recognition & Anti-Spoofing

- Model ONNX dimuat saat startup dari `public/models/`: `silent_face.onnx` (liveness), `w600k_r50.onnx` (ArcFace embedding), `det_10g.onnx` (SCRFD deteksi wajah), `AntiSpoofing_bin_1.5_128.onnx` (meta 128×128, scale 1.5). Jika gagal dimuat, server tidak start (`load_models()?`).
- `POST /api/web/face-enroll` — multipart `employee_id` + gambar: deteksi wajah, hitung embedding, simpan/upsert ke `face_embeddings` (menimpa bila sudah ada). Role: OWNER/MANAGER/CASHIER/EMPLOYEE.
- `POST /api/web/face-verify` — multipart `employee_id` + gambar: hitung embedding baru, bandingkan cosine similarity dengan embedding tersimpan; `matched = similarity >= THRESHOLD`. Error 404 bila belum enroll, 409 bila dimensi embedding berbeda (enroll ulang), 422 bila wajah tidak terdeteksi/gagal proses.
- `POST /api/web/face-anti-spoofing` — multipart `file` (maks 5 MB): dua lapis:
  1. Deteksi wajah (SCRFD) + model anti-spoof (SCRFD bbox) — fail-closed bila bukan wajah asli;
  2. Combined liveness (SilentFace ONNX + analisis tekstur, lap variance, moire, glare, saturasi, dll). Respons `is_real`, pesan generik `REAL FACE`/`SPOOF DETECTED` kecuali env `LIVENESS_DEBUG` aktif; file upload dihapus setelah inference.
- Ada endpoint/helper `remove` (hapus data wajah pegawai). Upload gambar disimpan sementara di upload dir lalu dibersihkan.

---

## 21. Integrasi WhatsApp

Fitur WhatsApp dibangun di atas crate `whatsapp-rust` (sesi per device disimpan di SQLite `WHATSAPP_DB_PATH`, default `./storage/whatsapp/whatsapp.db`). Bila fitur dimatikan/diinisialisasi gagal, POS tetap berjalan dan endpoint WhatsApp mengembalikan 503. Konfigurasi env: `WHATSAPP_ENABLED`, `WHATSAPP_AUTOSTART`, `WHATSAPP_SKIP_HISTORY_SYNC`, `WHATSAPP_DB_PATH`, `WHATSAPP_STORE_PATH`.

### 21.1 Manajemen Sesi (OWNER / MANAGER / SUPER_ADMIN untuk akun & koneksi)
- `GET /api/web/whatsapp/sessions`, `GET /sessions/{session_id}`, `GET /sessions/{session_id}/status`, `GET /sessions/{session_id}/ws` (WebSocket realtime: `ready`, `qr`, `status`, `error`), `POST /sessions`, `PUT /sessions/{session_id}`, `DELETE /sessions/{session_id}`.
- `POST /sessions/{id}/connect`, `/disconnect`, `/logout`, `/restart`.
- Slot device unik; nomor dinormalisasi ke digit dengan `08…` → `62…`; satu toko bisa punya beberapa sesi, satu sesi default. Otorisasi tetap lewat scope toko (token). Sesi dihapus menghentikan worker dan menghapus kredensial SQLite. Saat shutdown graceful, kredensial di-flush.

### 21.2 Pengiriman & Pengaturan
- OWNER / MANAGER / CASHIER (tenant-scoped):
  - `GET /api/web/whatsapp/message-logs` — riwayat log pengiriman (`PENDING` → `sent`/`failed`).
  - `GET /api/web/stores/{store_id}/whatsapp/settings`, `PUT ...` — pengaturan sesi default, footer struk, dll.
  - `POST /api/web/stores/{store_id}/whatsapp/send-receipt/{transaction_id}` — bangun struk dari data order tersimpan (tanpa hitung ulang), idempoten (struk terkirim tidak dikirim dua kali), pengirim: eksplisit → default setting → flag default → satu-satunya; identitas toko di header pesan.
  - `POST /api/web/whatsapp/send-message` — kirim teks via worker yang sudah login (`store_id`, `session_id` opsional, nomor tujuan dinormalisasi); jika user multi-toko dan `store_id` tidak dikirim → ditolak alih-alih menebak.
- Owner/Manager/SUPER_ADMIN mengelola pengaturan; pengiriman struk/pesan juga boleh CASHIER.

### 21.3 Template, Broadcast, Campaign & Reminder (Owner/Manager/SUPER_ADMIN)
- `GET|POST /api/web/whatsapp/templates`, `GET|PUT|DELETE /templates/{id}` — template pesan; nama template unik (scope toko), validasi.
- Broadcast: `GET|POST /api/web/whatsapp/broadcasts`, `GET|DELETE /{id}`, `GET /{id}/recipients`, `POST /{id}/send`, `POST /{id}/cancel`.
- Campaign: `GET|POST /api/web/whatsapp/campaigns`, `GET|DELETE /{id}`, `GET /{id}/recipients`, `POST /{id}/send`, `POST /{id}/cancel`.
- Reminder: `GET|POST /api/web/whatsapp/reminders`, `GET|PUT|DELETE /{id}`, `POST /{id}/send`, `POST /{id}/cancel`.
- Pengiriman selalu lewat **antrean**:
  - RabbitMQ (`RABBITMQ_ENABLED=true`, queue durable `pos.whatsapp.messaging`, prefetch, dll) bila tersedia;
  - fallback **in-process** (`tokio::sync::mpsc` + 2 worker) jika RabbitMQ gagal dihubungi — POS tetap berjalan.
  - Job at-least-once; consumer mengklaim baris penerima secara atomik (`PENDING → QUEUED`) sebelum kirim sehingga duplikat broker tidak mengirim dua kali.
  - Scheduler periodik (`MESSAGING_SCHEDULER_INTERVAL_SECS`, default 20 detik, `MESSAGING_BATCH_SIZE` 200) memproses reminder jatuh tempo, broadcast/campaign terjadwal, dan resume pekerjaan tertunda setelah restart.
  - `MESSAGING_MIN_GAP_MS` untuk jeda antar pengiriman.

### 21.4 Order dari Chat WhatsApp (masuk)
- Pelanggan mengirim perintah `#` ke akun WhatsApp toko (pesan non-`#` diabaikan):
  - `#menu` — daftar produk sellable (assignment aktif toko) + format harga rupiah;
  - `#order` (baris item seperti `1x Indomie Goreng` / `2x Kopi Susu`, format qty prefix/suffix);
  - `#ya` — konfirmasi: harga & stok divalidasi ulang dalam satu transaksi, stok dikurangi, order dibuat berstatus `PENDING`/`payment_status PENDING`, lalu QRIS dinamis (nominal = total order) dikirim jika toko punya QRIS aktif;
  - `#batal`, `#status`.
- Percakapan disimpan di `whatsapp_order_conversations` (dengan `chat_jid` asli untuk balasan).
- Admin (OWNER/MANAGER/CASHIER baca; OWNER/MANAGER kelola): `GET /api/web/whatsapp/orders`, `POST /orders/{id}/confirm` (kirim pemberitahuan "pembayaran dikonfirmasi" best-effort), `POST /orders/{id}/cancel` (mengembalikan stok).
- Status order WhatsApp: `PENDING | CONFIRMED | CANCELLED`; order terkait disimpan di `whatsapp_orders` dengan link ke order POS.

---

## 22. Landing Publik

- `GET /api/web/public/plans` — daftar paket langganan untuk halaman landing (tanpa JWT, tetap wajib `x-api-key`).
- `GET /api/web/public/stores` — daftar toko terbaru + jumlah toko terdaftar.

---

## 23. Struktur Data Utama (Entity)

- **Tenant & akun**: `users`, `stores`, `store_employees`, `employees`, `attendances`, `api_keys`, `refresh_tokens`, `password_reset_tokens`, `email_verification_tokens`, `login_otp_tokens`.
- **Katalog**: `categories`, `products`, `store_products`, `suppliers`, `stock_transfers`, `stock_transfer_items`, `stock_movements`.
- **Penjualan**: `carts`, `cart_items`, `orders`, `order_items`, `payments`, `discounts`, `discount_product_groups`, `discount_group_items`, `returns`, `return_items`, `debts`, `debt_payments`.
- **Keuangan & pengaturan**: `cash_registers`, `cash_sessions`, `cash_transactions`, `store_expenses`, `store_settings`, `store_payment_methods`, `payment_methods`, `store_qris_settings`, `platform_qris_settings`.
- **Pelanggan & loyalitas**: `customers`, `membership_tiers`, `loyalty_points`, `owner_loyalty_settings`.
- **Langganan platform**: `subscription_plans`, `plan_features`, `subscriptions`, `features`.
- **Operasional**: `notifications`, `complaint_tickets`, `audit_logs`, `face_embeddings`.
- **WhatsApp**: `whatsapp_sessions`, `whatsapp_store_settings`, `whatsapp_message_logs`, `whatsapp_templates`, `whatsapp_broadcasts`, `whatsapp_broadcast_recipients`, `whatsapp_campaigns`, `whatsapp_campaign_recipients`, `whatsapp_reminders`, `whatsapp_orders`, `whatsapp_order_conversations`.

---

## 24. Konfigurasi Environment

Lihat `.env.example`:

| Kategori | Variabel |
|---|---|
| Database | `DATABASE_URL`, `DATABASE_SCHEMA` (default `public`) |
| Redis | `REDIS_URL` |
| Logging | `RUST_LOG`, `DISCORD_LOGGING` (webhook untuk error level ERROR) |
| Auth & API Key | `API_KEY`, `TOKEN` (fallback), `JWT_SECRET` (wajib), `PUBLIC_API_KEY` |
| SMTP | `SMTP_USER`, `SMTP_PASS`, `SMTP_SERVER`, `SMTP_FROM` |
| HTTP / Cookie / CORS | `COOKIE_SECURE`, `CORS_ALLOWED_ORIGINS` |
| Backup | `DATABASE_BACKUP_DIR`, `PG_DUMP_BIN` |
| WhatsApp | `WHATSAPP_DB_PATH`, `WHATSAPP_STORE_PATH`, `WHATSAPP_ENABLED`, `WHATSAPP_AUTOSTART`, `WHATSAPP_SKIP_HISTORY_SYNC` |
| Antrean WhatsApp | `RABBITMQ_ENABLED`, `RABBITMQ_URL`, `RABBITMQ_QUEUE`, `RABBITMQ_PREFETCH`, `MESSAGING_MIN_GAP_MS`, `MESSAGING_SCHEDULER_INTERVAL_SECS`, `MESSAGING_BATCH_SIZE` |
| Path & face | `APP_BASE_DIR`, `UPLOAD_DIR`, `LIVENESS_DEBUG` (debug detail liveness) |

Catatan: `JWT_SECRET` wajib di-set (bila kosong fallback ke `TOKEN` dengan warning). Logging menulis ke file harian `src/storage/logs/app.log` dan mengirim error ke webhook Discord secara best-effort (spawn).

---

## 25. Detail Implementasi Penting

- **Startup (`main.rs`)**: install crypto provider rustls → load env → init logging → validasi `JWT_SECRET` → konek PostgreSQL → konek Redis (gagal tidak menghentikan server, hanya warning) → load model ONNX (gagal = server gagal start) → build `AppState` (DB, Redis, sesi model, `OnceLock` WhatsApp & messaging, `started_at`) → init `WhatsAppManager` (best-effort) + autostart sesi aktif → jalankan `QueueRuntime` (RabbitMQ fallback in-process) → build router → bind `0.0.0.0:3030` → graceful shutdown via Ctrl+C (flush kredensial WhatsApp).
- **Swagger UI** di `/swagger-ui/`, JSON OpenAPI di `/api-docs/openapi.json`, root `/` redirect sementara ke Swagger.
- **Public dir** (`public/`) disajikan sebagai static files fallback; upload gambar produk & QRIS disimpan di `public/uploads` dan diakses via URL `/uploads/...`.
- **Error JSON** seragam via `APIError`/`AppError` dengan kode internal (mis. 40 no token, 41 unauthorized, 43 role, 44 langganan tidak aktif, 50 internal). Detail DB hanya ke log, bukan ke response.
- **Audit log** append-only (`audit_logs`) untuk aksi sensitif: retur, stok, kas, loyalitas, supplier, backup, dll — menyimpan `module`, `action`, `entity_type`, `entity_id`, `store_id`, `user_id`, `description`, `metadata` (JSONB), `created_at`.
- **Transaksi atomik** pada checkout, retur approve, transfer stok, open/close kas, order WhatsApp — kunci baris (`FOR UPDATE`/lock query) mencegah oversell stok & race token.
- **Idempotensi struk WhatsApp** dan klaim atomik token/OTP/penerima broadcast.
- **Redis** (`RedisManager`): tes koneksi saat startup, cache daftar user (TTL 1 jam, disinkronkan setelah perubahan user), helper rate limiter tersedia; kegagalan Redis tidak mematikan server (koneksi dibuat lazy dan error ditangani).
- **Migrasi** dikelola crate `migration` (SeaORM migration, lihat `migration/README.md` untuk perintah `up`, `down`, `fresh`, `refresh`, `status`, `generate`). Seed termasuk `super_admin` (m20261227) dan `payment_methods` (m20261231).
- **Testing**: crate berisi unit test di beberapa service/helper (mis. format rupiah, parser item order WhatsApp, parsing URL database, QRIS CRC) dan integration test di `tests/test.rs`.

---

## 26. Daftar Ringkas Endpoint (per modul)

Semua endpoint di bawah prefix `/api/web`. Guard default = JWT valid; public = `x-api-key` saja.

| Modul | Endpoint utama | Role |
|---|---|---|
| Auth | `POST /auth/register`, `/auth/login`, `/auth/verify-otp`, `/auth/resend-otp`, `/auth/logout`, `/auth/refresh-token`, `/auth/forgot-password`, `/auth/reset-password`, `/auth/verify-email`, `/auth/resend-verification`, `PATCH /auth/change-password`, `POST /email` | Public (rate-limited) |
| API Key | `GET/POST /apikey`, `PUT/DELETE /apikey/{id}` | OWNER |
| User | `GET/POST /user`, `PUT/DELETE /user/{id}` | OWNER, MANAGER |
| Landing | `GET /public/plans`, `GET /public/stores` | Public |
| Store | `GET /store` (semua role toko), `POST /store`, `PUT/DELETE /store/{id}` (OWNER/MANAGER), `GET /store-setting` (OWNER/MANAGER/CASHIER), `PUT /store-setting` (OWNER) | OWNER/MANAGER tulis |
| Employee | `GET/POST /employee`, `GET/PUT/DELETE /employee/{id}`, `PUT /employee/{employee_id}/store/{store_id}` | Baca CASHIER+; tulis OWNER/MANAGER |
| Attendance | `GET/POST /attendance`, `POST /attendance/check-in`, `POST /attendance/check-out`, `PUT/DELETE /attendance/{id}` | Baca semua role; manage OWNER/MANAGER/CASHIER |
| Category | `GET /category`, `GET /category/{id}`, `POST /category`, `PUT/DELETE /category/{id}` | Baca CASHIER+; tulis OWNER |
| Product | `GET /product`, `GET /product/{id}`, `POST /product`, `PUT/DELETE /product/{id}` | Baca CASHIER+; tulis OWNER |
| Store Product | `GET /store-product`, `POST /store-product/assign`, `POST /store-product/assign/bulk`, `PUT/DELETE /store-product/{id}` | Baca CASHIER+; tulis OWNER/MANAGER |
| Stock | `GET /stock`, `POST /stock/reduce`, `POST /stock/adjust`, `PUT /stock/min`, `GET /stock/movements` | OWNER, MANAGER |
| Stock Transfer | `GET/POST /stock-transfers`, `GET /{id}`, `POST /{id}/send`, `/receive`, `/cancel` | OWNER, MANAGER |
| Supplier | `GET/POST /supplier`, `GET /supplier/summary`, `GET/PUT/DELETE /supplier/{id}` | Baca CASHIER+; kelola OWNER/MANAGER |
| Customer | `GET/POST /customer`, `GET/PUT/DELETE /customer/{id}` | CASHIER+ |
| Loyalty | `GET/POST /loyalty/members`, `GET /members/summary`, `GET/PUT /members/{id}`, `POST /members/{id}/adjust-points`, `GET /members/{id}/checkout-info`, `GET /loyalty/points`, `GET/PUT /loyalty/settings`, `GET /loyalty/audit-logs` | Baca CASHIER+; kelola OWNER/MANAGER |
| Membership Tier | `GET/POST /membership-tier`, `GET/PUT/DELETE /membership-tier/{id}`, `PATCH /membership-tier/{id}/active` | Baca CASHIER+; kelola OWNER/MANAGER |
| Cart | `POST/GET /cart`, `GET/DELETE /cart/{id}`, `POST /cart/{id}/items`, `PUT/DELETE /cart/{id}/items/{item_id}`, `DELETE /cart/{id}/items` | OWNER, MANAGER, CASHIER |
| Checkout | `POST /checkout` | OWNER, MANAGER, CASHIER |
| Order | `GET /order` | OWNER, MANAGER, CASHIER |
| Discount | `GET/POST /discount`, `GET/PUT/DELETE /discount/{id}`, `PATCH /discount/{id}/active` | Baca CASHIER+; kelola OWNER/MANAGER |
| Debt | `GET/POST /debt`, `GET/PUT/DELETE /debt/{id}`, `GET/POST /debt/{id}/payment`, `GET /debt/summary` | Baca & catat cicilan CASHIER+; buat/ubah/hapus OWNER/MANAGER |
| Return | `GET /returns`, `GET /returns/invoice/{no}`, `GET /returns/{id}`, `POST /{id}/approve`, `POST /{id}/reject`, `GET /audit-logs` | Buat/baca CASHIER+; approve OWNER/MANAGER |
| Cash | `GET /cash-register`, `GET /cash-session`, `POST /cash-session/open`, `GET /cash-session/active`, `GET /{id}`, `POST /{id}/close`, `GET /{id}/report`, `GET/POST /cash-transaction`, `GET /cash-report` | OWNER, MANAGER, CASHIER |
| Store Expense | `GET/POST /store-expense`, `GET /summary`, `GET/PUT/DELETE /store-expense/{id}` | OWNER, MANAGER |
| Payment Method | `GET /payment-method`, `PATCH /payment-method/{id}` | CASHIER+ |
| Dashboard | `GET /dashboard/summary`, `/store-performance`, `/sales-trend` | OWNER, MANAGER |
| Report | `GET /report`, `GET /report/transactions` | OWNER, MANAGER |
| Owner Report | `GET /owner-report`, `GET /owner-report/inventory-valuation` | OWNER |
| Store QRIS | `GET/POST/PUT/DELETE /store-qris`, `GET /store-qris/qr` | OWNER (QR POS: OWNER/MANAGER/CASHIER) |
| Platform QRIS | `GET/POST/PUT/DELETE /admin/subscription-qris` | SUPER_ADMIN |
| Subscription | `GET /subscribe/plans`, `GET/POST /subscribe`, `GET /subscribe/qris`, `GET /subscribe/features`, `GET/POST/PUT/DELETE /admin/subscription-plans`, `PUT /admin/subscription-plans/{id}/features` | OWNER/MANAGER; admin SUPER_ADMIN |
| Feature | `GET/POST /admin/features`, `PUT/DELETE /admin/features/{id}`, `GET/PUT /admin/subscription-plans/{id}/features` | SUPER_ADMIN |
| Super Admin | `GET /summary`, `/registrants`, `/stores`, `/subscribers`, `/transactions`, `/system-monitoring`, `/complaints`, `/database-backups`, `PATCH /subscriptions/{id}/confirm`, `PATCH /complaints/{id}`, `POST /notifications/broadcast` | SUPER_ADMIN |
| Notification | `GET /notifications`, `GET /unread-count`, `POST /read-all`, `PATCH /{id}/read` | Semua role terautentikasi |
| Complaint | `POST/GET /complaints`, `GET/PATCH /super-admin/complaints`, `/super-admin/complaints/{id}` | OWNER/MANAGER/CASHIER (tiket sendiri); SUPER_ADMIN (semua) |
| Face | `POST /face-enroll`, `/face-verify`, `/face-anti-spoofing` | OWNER/MANAGER/CASHIER/EMPLOYEE |
| WhatsApp Sesi | `GET/POST /sessions`, `GET/PUT/DELETE /sessions/{id}`, `GET /sessions/{id}/status`, `GET /sessions/{id}/ws`, `POST /sessions/{id}/connect`, `POST /sessions/{id}/disconnect`, `POST /sessions/{id}/logout`, `POST /sessions/{id}/restart`, `GET /message-logs`, `GET/PUT /stores/{store_id}/whatsapp/settings`, `POST /stores/{store_id}/whatsapp/send-receipt/{transaction_id}`, `POST /whatsapp/send-message` | Akun/koneksi OWNER/MANAGER; struk/pesan OWNER/MANAGER/CASHIER; baca OWNER/MANAGER/CASHIER |
| WhatsApp Messaging | Template: `GET/POST /whatsapp/templates`, `GET/PUT/DELETE /whatsapp/templates/{id}`; Broadcast: `GET/POST /whatsapp/broadcasts`, `GET/DELETE /whatsapp/broadcasts/{id}`, `GET /{id}/recipients`, `POST /{id}/send`, `POST /{id}/cancel`; Campaign & Reminder serupa | Baca OWNER/MANAGER/CASHIER; kelola OWNER, MANAGER (SUPER_ADMIN bypass) |
| WhatsApp Order | `GET /whatsapp/orders`, `POST /whatsapp/orders/{id}/confirm`, `POST /whatsapp/orders/{id}/cancel` | Baca CASHIER+; kelola OWNER/MANAGER |

> Catatan: daftar di atas mengikuti definisi route di `src/routes/*.rs`. Beberapa method tambahan (mis. delete/hapus item/assign/create lewat service) tersedia di service/handler meskipun route tertentu mungkin didefinisikan bersyarat atau di router khusus. Lihat `/swagger-ui/` untuk daftar aktual yang terdaftar di OpenAPI.
