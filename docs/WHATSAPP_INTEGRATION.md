# Integrasi WhatsApp (whatsapp-rust)

Dokumen ini menjelaskan integrasi WhatsApp pada POS Multistore: arsitektur,
konfigurasi, migrasi, API REST, protokol WebSocket, alur pengiriman struk, dan
hasil pengujian.

## 1. Ringkasan

- Engine: [`whatsapp-rust`](https://crates.io/crates/whatsapp-rust) `0.8`.
- Satu `WhatsAppManager` per proses server; setiap akun WhatsApp memiliki
  worker Tokio sendiri (`Bot::spawn`).
- **Tidak ada koneksi WhatsApp per request HTTP.** Request hanya membaca
  metadata atau menitipkan pesan ke client yang sudah hidup.
- Multi-tenant: `store_id`/`session_id` dari klien hanya dianggap permintaan dan
  selalu divalidasi terhadap scope user (`services::scope`).
- Kredensial sesi disimpan di SQLite milik `whatsapp-rust`
  (`WHATSAPP_DB_PATH`), **tidak pernah** dikirim lewat REST. PostgreSQL hanya
  menyimpan metadata sesi (`device_slot`, status, nomor, dll.).
- Beberapa akun WhatsApp per toko; default per toko bisa diatur.
- QR dikirim realtime lewat WebSocket; REST hanya mengembalikan status.

## 2. Struktur kode

| Lapisan | Lokasi |
| --- | --- |
| Entity | `entity/src/whatsapp_sessions.rs`, `whatsapp_message_logs.rs`, `whatsapp_store_settings.rs`, `store_qris_settings.rs` |
| Migration | `migration/src/m20261220_000000_create_whatsapp_integration.rs`, `m20261221_000000_fix_payments_change_amount_column.rs`, `m20261224_000000_create_store_qris_settings.rs` |
| DTO | `src/dtos/dto_whatsapp.rs`, `dto_store_qris.rs` |
| Repository | `src/repositories/whatsapp_repository.rs`, `store_qris_repository.rs` |
| Service (aturan bisnis) | `src/services/whatsapp_service.rs`, `store_qris_service.rs` |
| Utilitas QRIS | `src/helpers/qris.rs` (decode/EMVCo/CRC/render) |
| Runtime engine | `src/services/whatsapp/{manager,receipt,status,ws}.rs` |
| Handler HTTP | `src/handlers/whatsapp_handlers.rs` |
| Route + guard | `src/routes/whatsapp_routes.rs` |
| Konfigurasi | `src/config/whatsapp.rs` |
| Frontend | `frontend_pos_react/src/features/whatsapp`, `pages/whatsapp`, `components/pos/WhatsAppReceiptDialog.tsx` |

Status sesi: `CREATED`, `INITIALIZING`, `WAITING_FOR_QR`, `CONNECTING`,
`CONNECTED`, `DISCONNECTED`, `RECONNECTING`, `LOGGED_OUT`, `ERROR`.

## 3. Konfigurasi environment

Tambahkan ke `.env` backend:

```dotenv
# Database SQLite kredensial sesi (jangan di-commit / jangan diekspos)
WHATSAPP_DB_PATH=./storage/whatsapp/whatsapp.db
# Direktori penyimpanan lokal pendukung
WHATSAPP_STORE_PATH=./storage/whatsapp
# Aktifkan fitur secara global
WHATSAPP_ENABLED=true
# Pulihkan sesi aktif saat server start
WHATSAPP_AUTOSTART=true
# POS tidak butuh riwayat chat
WHATSAPP_SKIP_HISTORY_SYNC=true

# Antrean broadcast/campaign/reminder (RabbitMQ)
RABBITMQ_ENABLED=true
RABBITMQ_URL=amqp://guest:guest@127.0.0.1:5672/%2f
RABBITMQ_QUEUE=pos.whatsapp.messaging
RABBITMQ_PREFETCH=10
MESSAGING_MIN_GAP_MS=50
MESSAGING_SCHEDULER_INTERVAL_SECS=20
MESSAGING_BATCH_SIZE=200
```

Bila `WHATSAPP_ENABLED=false` (atau database gagal dibuka), endpoint WhatsApp
mengembalikan `503 Service Unavailable` dan fitur POS lain tetap berjalan.

Bila `RABBITMQ_ENABLED=false` atau RabbitMQ tidak dapat dihubungi saat start,
backend otomatis memakai antrean **in-process** (`tokio::sync::mpsc`) sehingga
POS tetap berjalan. Job bersifat *at-least-once*: consumer mengklaim baris
penerima (`PENDING → QUEUED`) secara atomik sebelum mengirim, jadi duplikat dari
broker tidak mengirim pesan dua kali.

## 4. Setup & migrasi

```powershell
# 1. Pasang dependency & migrasi
cargo fetch
cargo run -p migration -- up
cargo run -p migration -- status

# 2. Jalankan backend
cargo run

# 3. (opsional) cek rollback migrasi WhatsApp
cargo run -p migration -- down -n 1
cargo run -p migration -- up
```

Migrasi membuat:

- `whatsapp_sessions` — metadata akun (tanpa kredensial), termasuk
  `device_slot` unik yang menunjuk slot di SQLite `whatsapp-rust`.
- `whatsapp_message_logs` — riwayat keluar (`PENDING`/`SENT`/`FAILED`).
- `whatsapp_store_settings` — saklar notifikasi per toko + akun default.

Migrasi `m20261221_000000_fix_payments_change_amount_column` merapikan kolom
historis `payments."change_amount "` menjadi `payments.change_amount` agar
pembacaan struk tidak gagal.

## 5. Hak akses

| Operasi | Role |
| --- | --- |
| Lihat akun, status, riwayat, pengaturan | `OWNER`, `MANAGER`, `CASHIER`, `SUPER_ADMIN` |
| Buat/ubah/hapus akun, connect/disconnect/logout/restart, ubah pengaturan | `OWNER`, `MANAGER`, `SUPER_ADMIN` |
| Kirim struk / pesan manual | `OWNER`, `MANAGER`, `CASHIER`, `SUPER_ADMIN` |

`role_guard` hanya lapisan pertama. Service **selalu** memeriksa apakah
`store_id`/`session_id` berada dalam scope user; permintaan lintas tenant
ditolak `403` atau `404` (tanpa membocorkan keberadaan data).

## 6. API REST

Base URL: `/api/web`. Autentikasi memakai cookie/JWT seperti endpoint lain.

### Akun WhatsApp

| Method | Path | Keterangan |
| --- | --- | --- |
| `GET` | `/whatsapp/sessions` | Daftar akun (pagination: `page`, `page_size`, `search`, `order_by`, `order_direction`) |
| `GET` | `/whatsapp/sessions/{session_id}` | Detail akun |
| `POST` | `/whatsapp/sessions` | Buat akun (`store_id`, `name`, `is_default`) |
| `PUT` | `/whatsapp/sessions/{session_id}` | Ubah `name`/`is_default`/`enabled` |
| `DELETE` | `/whatsapp/sessions/{session_id}` | Hapus akun + kredensial slot |
| `POST` | `/whatsapp/sessions/{session_id}/connect` | Mulai worker (idempoten); QR muncul di WebSocket |
| `POST` | `/whatsapp/sessions/{session_id}/disconnect` | Hentikan koneksi (data pairing tetap) |
| `POST` | `/whatsapp/sessions/{session_id}/logout` | Logout + hapus kredensial; perlu pairing ulang |
| `POST` | `/whatsapp/sessions/{session_id}/restart` | Reset slot dan mulai pairing baru |
| `GET` | `/whatsapp/sessions/{session_id}/status` | Snapshot status + `worker_running` |

### Pengiriman

| Method | Path | Keterangan |
| --- | --- | --- |
| `POST` | `/stores/{store_id}/whatsapp/send-receipt/{transaction_id}` | Kirim struk order |
| `POST` | `/whatsapp/send-message` | Kirim pesan manual |
| `GET` | `/whatsapp/message-logs` | Riwayat (`store_id`, `session_id`, `transaction_id`, `message_type`, `status`, pagination) |

Body `send-receipt`:

```json
{
  "session_id": 12,
  "phone_number": "081234567890",
  "force": false
}
```

- `session_id` kosong → akun default pengaturan → akun bertanda default →
  satu-satunya akun aktif.
- `phone_number` kosong → nomor pelanggan order → telepon pengiriman.
- `force=false` dan struk order tersebut sudah `SENT` → tidak dikirim ulang
  (respons memuat log lama). `force=true` untuk kirim ulang.

Struk **hanya** dibangun dari data yang sudah tersimpan (`orders`,
`order_items`, `payments`, `customers`, `store_settings`, `stores`) — tidak ada
perhitungan ulang nominal di sisi WhatsApp.

#### Header identitas toko

Semua pesan keluar diawali identitas toko dari tabel `stores`:

```text
*<name_store>*
<addres_store>
Telp: <number_store>

<isi pesan>
```

Header berlaku untuk balasan bot order, konfirmasi pembayaran, caption QRIS,
pesan manual, struk, reminder, dan kampanye. Field kosong dilewati. Bila pesan
sudah memuat nama toko dan nomor teleponnya (mis. teks struk yang menyusun
header sendiri), header tidak ditambahkan lagi. Teks yang dicatat di
`whatsapp_message_logs.message_content` adalah teks final yang dikirim.
Implementasi: `src/services/whatsapp/header.rs`.

### Pengaturan toko

| Method | Path | Keterangan |
| --- | --- | --- |
| `GET` | `/stores/{store_id}/whatsapp/settings` | Saklar notifikasi + akun default |
| `PUT` | `/stores/{store_id}/whatsapp/settings` | Ubah pengaturan (`store_id` di path adalah sumber kebenaran) |

```json
{
  "store_id": 3,
  "receipt_enabled": true,
  "sale_notification_enabled": true,
  "refund_notification_enabled": false,
  "default_session_id": 12
}
```

## 7. WebSocket QR & status

```
GET /api/web/whatsapp/sessions/{session_id}/ws
```

Upgrade WebSocket pada origin yang sama (cookie autentikasi ikut dikirim).
Pesan server (JSON, field `type`):

```json
{ "type": "ready", "session_id": 12, "status": "CREATED", "phone_number": null }
{ "type": "qr", "session_id": 12, "code": "2@...", "timeout_secs": 60 }
{ "type": "status", "session_id": 12, "status": "CONNECTED" }
{ "type": "status", "session_id": 12, "status": "ERROR", "error": "..." }
{ "type": "error", "message": "Session worker is not running; call connect first" }
```

- Saat klien baru masuk, server mengirim snapshot status **dan QR terakhir**
  (bila masih ada), sehingga tidak kehilangan QR karena terlambat connect.
- QR baru diterbitkan otomatis oleh engine; klien cukup menampilkan QR terbaru.
- Alur frontend: `POST .../connect` lalu buka WebSocket dan render QR.

## 8. Alur kerja kasir (POS)

1. Checkout selesai → modal sukses menampilkan tombol
   **Kirim Struk via WhatsApp**.
2. Dialog meminta nomor tujuan (opsional; default dari data pelanggan order).
3. Backend membangun teks struk dari data tersimpan, menyimpan log `PENDING`,
   lalu mengirim lewat client yang sudah login.
4. Hasil:
   - `SENT` → log berisi `whatsapp_message_id`.
   - `FAILED` → log menyimpan `error_message`; UI menawarkan **Kirim Ulang**
     (dengan `force=true`).

## 9. Keamanan & ketahanan

- Kredensial tidak pernah ada di DTO/response; hanya di SQLite `whatsapp-rust`.
- `device_slot` unik di PostgreSQL mencegah dua sesi memakai slot yang sama.
- `start` diserialisasi (`lifecycle` mutex) dan idempoten — tidak ada
  inisialisasi/duplikasi koneksi.
- `WHATSAPP_AUTOSTART=true` memulihkan sesi `enabled` yang belum `LOGGED_OUT`
  saat server restart.
- Shutdown `Ctrl+C` memanggil `shutdown_all` agar kredensial di-flush.
- Event handler tidak memblokir protokol: status ditulis ke PostgreSQL oleh
  task penulis terpisah (coalescing per sesi).
- Endpoint baca/manage/kirim memiliki concurrency limiter + security headers.

## 10. Pengujian

Perintah:

```powershell
cargo check
cargo test --test test
cargo run -p migration -- status
```

Hasil terakhir:

- `cargo check` — berhasil (hanya warning pre-existing di modul lain).
- `cargo test --test test` — **22 passed, 0 failed**, termasuk
  `whatsapp_integration_flow`:
  - pembuatan dua akun pada satu toko (slot berbeda),
  - pergantian akun default,
  - status & `worker_running`,
  - pengaturan toko + validasi `default_session_id` lintas toko,
  - pengiriman pesan tanpa koneksi → log `FAILED` (bukan 5xx),
  - riwayat pesan tenant-scoped,
  - struk untuk order tidak ada → `404`,
  - isolasi tenant (pemilik lain tidak bisa melihat/mengakses akun),
  - penghapusan akun.
- `whatsapp_messaging_flow` — CRUD template, broadcast, campaign, reminder,
  validasi audiens/`recurrence`, isolasi tenant, dan pembersihan data.
- `store_qris_flow` — unggah QRIS statis (decode → validasi EMVCo), penolakan
  gambar non-QR, baca ulang, nonaktifkan, dan hapus; unit test
  `helpers::qris` memverifikasi CRC dan render/decode QR.
- `cargo run -p migration -- status` — seluruh migrasi `Applied`.
- Migrasi `m20261222_000000_create_whatsapp_messaging` diuji `up → down → up`.
- Frontend: `npx tsc -b` bersih dan `npx vite build` berhasil.

> Catatan: `cargo test` menjalankan tes paralel; bila server baru saja start,
> jalankan sekali lagi bila muncul error koneksi sesaat.

## 11. Broadcast, template, campaign & reminder

Semua fitur bersifat **per toko** dan memakai antrean yang sama dengan worker
WhatsApp yang sudah ada (tidak membuat koneksi baru per request).

Migrasi `m20261222_000000_create_whatsapp_messaging` membuat:

- `whatsapp_templates` — template pesan (`RECEIPT`/`REMINDER`/`PROMO`/
  `FOLLOW_UP`/`CUSTOM`), unik per `(store_id, name)`.
- `whatsapp_broadcasts` + `whatsapp_broadcast_recipients` — siaran satu kali
  dengan status `DRAFT → QUEUED → RUNNING → COMPLETED|FAILED|CANCELLED`.
- `whatsapp_campaigns` + `whatsapp_campaign_recipients` — kampanye terjadwal
  dengan `throttle_per_minute`.
- `whatsapp_reminders` — pengingat per pelanggan (sekali atau berulang:
  `NONE`/`DAILY`/`WEEKLY`/`MONTHLY`).

### Endpoint

| Method | Path | Keterangan |
| --- | --- | --- |
| `GET`/`POST` | `/whatsapp/templates` | Daftar / buat template |
| `GET`/`PUT`/`DELETE` | `/whatsapp/templates/{id}` | Detail / ubah / hapus |
| `GET`/`POST` | `/whatsapp/broadcasts` | Daftar / buat broadcast |
| `GET`/`DELETE` | `/whatsapp/broadcasts/{id}` | Detail / hapus |
| `POST` | `/whatsapp/broadcasts/{id}/send` | Antrekan pengiriman |
| `POST` | `/whatsapp/broadcasts/{id}/cancel` | Batalkan |
| `GET` | `/whatsapp/broadcasts/{id}/recipients` | Status per penerima |
| `GET`/`POST` | `/whatsapp/campaigns` | Daftar / buat campaign |
| `GET`/`DELETE` | `/whatsapp/campaigns/{id}` | Detail / hapus |
| `POST` | `/whatsapp/campaigns/{id}/send` | Mulai kampanye |
| `POST` | `/whatsapp/campaigns/{id}/cancel` | Batalkan |
| `GET` | `/whatsapp/campaigns/{id}/recipients` | Status per penerima |
| `GET`/`POST` | `/whatsapp/reminders` | Daftar / buat reminder |
| `GET`/`PUT`/`DELETE` | `/whatsapp/reminders/{id}` | Detail / ubah / hapus |
| `POST` | `/whatsapp/reminders/{id}/send` | Kirim sekarang |
| `POST` | `/whatsapp/reminders/{id}/cancel` | Batalkan |

### Antarmuka frontend

Halaman **Pesan & Siaran** (`/whatsapp-messaging`, menu Administrasi) berisi tab
Template, Siaran, Campaign, dan Pengingat. Semua aksi memakai
`whatsappMessagingApi` (RTK Query) dan hanya memicu enqueue; pengiriman tetap
diproses oleh worker antrean. Tombol buat dinonaktifkan sampai toko aktif dipilih
di header, sedangkan daftar dapat menampilkan seluruh toko yang dapat diakses.

Contoh body broadcast:

```json
{
  "store_id": 3,
  "name": "Promo Akhir Tahun",
  "template_id": 12,
  "audience": "MEMBERS",
  "send_now": true
}
```

`audience` mendukung `ALL` (pelanggan aktif), `MEMBERS`, `BIRTHDAY` (ulang
tahun hari ini), `INACTIVE`, dan `CUSTOM` (wajib `customer_ids`). `session_id`
opsional; bila kosong dipakai akun default toko. `store_id` dari klien selalu
divalidasi terhadap scope user di service.

## 12. Order dari chat WhatsApp (pesan masuk)

Pelanggan dapat membuat pesanan langsung dari chat ke akun WhatsApp toko.
Bot berjalan di dalam worker sesi yang sudah hidup (handler
`Event::Messages`), jadi **tidak** membuka koneksi WhatsApp baru per pesan.
Bot hanya membalas pesan yang diawali `#`, sehingga chat biasa tidak terganggu.

Migrasi `m20261223_000000_create_whatsapp_orders` membuat:

- `whatsapp_order_conversations` — keranjang sementara per
  `(session_id, phone_number)`; dihapus setelah pesanan dibuat/dibatalkan.
- `whatsapp_orders` — tautan order POS (`orders.id`) ke asal percakapan
  WhatsApp, sehingga daftar/pembatalan bisa dibatasi ke order WhatsApp saja.

### Perintah chat

| Perintah | Fungsi |
| --- | --- |
| `#menu` | Daftar produk (maks. 20) beserta SKU dan harga |
| `#order` + daftar | Menyusun keranjang; tiap baris `2x Nama`, `Nama x2`, atau `Nama 2` |
| `#ya` | Membuat order dari keranjang (validasi stok & harga ulang) |
| `#batal` | Mengosongkan keranjang |
| `#status` | Status pesanan WhatsApp terakhir nomor tersebut |
| `#help` | Petunjuk singkat |

Contoh:

```text
#order
1x Indomie Goreng
2x Kopi Susu
#ya
```

Pencocokan produk memakai SKU lebih dulu, lalu nama persis, lalu pencarian
sebagian. Bila hasil pencarian ambigu, bot membalas daftar kandidat dan
meminta pelanggan mengirim SKU yang tepat.

### Pembuatan order

Saat `#ya`, repository membuka satu transaksi database:

1. Kunci baris percakapan (`SELECT ... FOR UPDATE`) agar dua `#ya` beruntun
   tidak menghasilkan dua order.
2. Kunci dan validasi ulang `store_products` (stok, harga, `is_active`).
3. Buat `orders` (`status`/`payment_status` = `PENDING`,
   `payment_method_id` = `WHATSAPP`, `user_id` = `stores.owner_id`),
   `order_items`, dan `payments` (`PENDING`).
4. Kurangi `store_products.stock` dan hapus keranjang.

Tidak ada syarat sesi kas terbuka; pembayaran dilakukan di kasir atau
dikonfirmasi lewat dashboard.

### Endpoint admin

| Method | Path | Keterangan |
| --- | --- | --- |
| `GET` | `/whatsapp/orders` | Daftar order WhatsApp (`page`, `page_size`, `search`, `status`, `store_id`) |
| `POST` | `/whatsapp/orders/{order_id}/confirm` | Tandai sudah dibayar (`COMPLETED`/`PAID`) lalu kirim pesan konfirmasi pembayaran ke pelanggan |
| `POST` | `/whatsapp/orders/{order_id}/cancel` | Batalkan & kembalikan stok |

`order_id` adalah `orders.id`. Daftar dibatasi scope toko user; konfirmasi dan
pembatalan hanya untuk `OWNER`, `MANAGER`, atau `SUPER_ADMIN` pada toko yang
boleh diakses. Pembatalan menolak order yang sudah dibayar.

Setelah konfirmasi berhasil (status berubah dari `PENDING`), backend mengirim
pesan teks ke pelanggan lewat sesi WhatsApp toko: *“Pembayaran Anda sudah
berhasil dan terkonfirmasi.”* beserta nomor pesanan dan total. Pesan dicatat di
`whatsapp_message_logs` dengan `message_type = ORDER_PAID`. Pengiriman bersifat
best-effort: bila sesi sedang tidak terhubung, konfirmasi tetap berhasil dan
hanya kegagalan kirim yang dicatat. Konfirmasi ulang pada order yang sudah
`PAID` tidak mengirim pesan lagi.

Tujuan pengiriman memakai JID asli percakapan yang disimpan di
`whatsapp_orders.chat_jid` (mis. `…@lid` atau `…@s.whatsapp.net`). Alamat ini
wajib dipakai apa adanya karena `phone_number` bisa berisi LID, bukan nomor
telepon; menebak tipe JID dari digit saja membuat server menolak dengan
`400 bad-request`. Untuk order lama yang belum punya `chat_jid`, backend
memeriksa apakah user id tersebut dikenal sebagai LID lalu memilih JID yang
sesuai.

### Antarmuka frontend

Tab **Order WA** pada halaman `/whatsapp-messaging` menampilkan nomor pesanan,
pemesan, item, total, status, dan aksi Konfirmasi/Batal. Data diambil lewat
`whatsappMessagingApi` (`useListWhatsAppOrdersQuery`,
`useConfirmWhatsAppOrderMutation`, `useCancelWhatsAppOrderMutation`).

## 13. QRIS dinamis untuk order WhatsApp

Setiap toko mengunggah **satu** gambar QRIS statis (dari bank/e-wallet) di
halaman **Pengaturan → QRIS**. Pengaturan bersifat **per toko**: QRIS yang
diunggah pada toko A tidak dipakai toko B, meskipun pemiliknya sama. Saat
pelanggan mengetik `#ya` di toko tersebut dan order berhasil dibuat, backend
menyisipkan nominal order ke payload QRIS lalu mengirim QR dinamis sebagai
gambar WhatsApp.

### Alur teknis

1. `POST /store-qris` (multipart) menerima gambar JPG/PNG (maks 5 MB).
2. Gambar di-decode dengan `rqrr` menjadi payload EMVCo; payload divalidasi
   (`000201…`, country `ID`, CRC benar) sebelum disimpan.
3. Gambar asli dikompres lewat `helpers::upload::process_image` dan disimpan di
   `/uploads/<uuid>.png` untuk pratinjau dashboard; payload statis disimpan di
   `store_qris_settings.payload`.
4. Saat `#ya` membuat order, `StoreQrisService::build_dynamic_for_store`
   membangun payload dinamis: tag `01 = 12`, tag `54 = total order` (rupiah
   bulat), tag `55` dibuang, lalu CRC-16/CCITT-FALSE (tag `63`) dihitung ulang.
5. Payload di-render menjadi PNG (library `qrcode`) dan dikirim lewat
   `client.upload` → `media::image_message` → `client.send_message`, memakai
   worker WhatsApp yang sudah hidup. Setiap pengiriman dicatat pada
   `whatsapp_message_logs` dengan `message_type = ORDER_QRIS`.
6. Di halaman **POS**, saat kasir memilih metode **QRIS** pada modal
   pembayaran, frontend memanggil `GET /store-qris/qr` dengan `amount = total`
   lalu menampilkan gambar QR dinamis di bawah pilihan metode pembayaran.
   Tampilan ini mengikuti saklar `pos_enabled`.

Bila toko belum mengunggah QRIS atau menonaktifkannya, order tetap dibuat dan
balasan teks tetap dikirim tanpa QR. Nomor pesanan hanya muncul di caption
WhatsApp (tidak di payload QR) agar struktur TLV tetap sederhana.

Tabel `store_qris_settings` (migrasi
`m20261224_000000_create_store_qris_settings`):

| Kolom | Keterangan |
| --- | --- |
| `store_id` | Unik; satu QRIS per toko (FK `stores.id`, cascade) |
| `payload` | Payload QRIS statis hasil decode (EMVCo) |
| `image_url` | Path gambar asli untuk pratinjau (`/uploads/...`) |
| `merchant_name` | Nama merchant (tag `59`) hasil decode |
| `is_active` | Saklar kirim otomatis ke pesanan WhatsApp |
| `pos_enabled` | Saklar tampilkan QR dinamis di modal pembayaran POS |

### Endpoint

| Method | Path | Keterangan |
| --- | --- | --- |
| `GET` | `/store-qris?store_id=…` | Baca pengaturan QRIS toko |
| `GET` | `/store-qris/qr?store_id=…&amount=…` | QR dinamis PNG (base64) untuk kasir; `data` null bila `pos_enabled` nonaktif |
| `POST` | `/store-qris` | Unggah gambar (multipart: `store_id`, `image`) |
| `PUT` | `/store-qris` | Ubah saklar (`store_id`, `is_active`, `pos_enabled`) |
| `DELETE` | `/store-qris?store_id=…` | Hapus QRIS + file gambar |

Endpoint pengaturan dijaga `role_guard(["OWNER"])`; endpoint QR kasir boleh
diakses `OWNER`, `MANAGER`, dan `CASHIER` (SUPER_ADMIN lolos). `store_id`
selalu divalidasi terhadap scope user. File `/uploads/` lama dihapus dengan
pengecekan nama file agar tidak terjadi path traversal.
