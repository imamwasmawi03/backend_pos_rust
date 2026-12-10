# Feature Development Guide
## Trixora POS API — Rust, Axum, SeaORM, PostgreSQL, Redis, dan OpenAPI

Dokumen ini adalah checklist standar untuk membuat feature baru secara konsisten di proyek Trixora POS API.

> Contoh nama feature di dokumen ini adalah `store`. Ganti `store` dengan nama feature yang sedang dibuat.

---

## 1. Arsitektur Feature

Alur request yang diharapkan:

```text
HTTP Request
    ↓
Router
    ↓
Middleware (authentication / role / rate limit / security headers)
    ↓
Handler (Axum + HTTP status + OpenAPI path)
    ↓
Service (validasi + aturan bisnis + pemetaan error)
    ↓
Repository (query database melalui SeaORM)
    ↓
Entity / PostgreSQL
```

DTO digunakan untuk memisahkan bentuk request/response API dari entity database. Redis hanya ditambahkan bila feature memang membutuhkan cache atau invalidasi cache.

## 2. Struktur Folder

Sesuaikan dengan struktur aktual proyek. Contoh:

```text
src/
├── dtos/
│   └── dto_<feature>.rs
├── repositories/
│   └── <feature>_repository.rs
├── services/
│   └── <feature>_service.rs
├── handlers/
│   └── <feature>_handler.rs
├── routes/
│   └── <feature>_routes.rs
├── middlewares/
├── helpers/
└── ...
entity/
└── src/
    └── ...
migration/
└── src/
    └── ...
```

Gunakan konvensi penamaan yang sudah dipakai di proyek. Jangan membuat file duplikat hanya karena contoh ini menggunakan nama berbeda.

---

## 3. Checklist Implementasi

### Tahap A — Rancang feature

- [ ] Tentukan tujuan feature dan siapa yang boleh mengaksesnya.
- [ ] Tentukan endpoint dan HTTP method.
- [ ] Tentukan field database, tipe data, nullable, default, dan relasi.
- [ ] Tentukan validasi input.
- [ ] Tentukan format response dan error.
- [ ] Tentukan apakah feature membutuhkan Redis/cache.
- [ ] Tentukan aturan kepemilikan data (misalnya `owner_id`).

### Tahap B — Migration dan Entity

Jika feature membutuhkan tabel baru atau perubahan schema:

- [ ] Buat migration SeaORM.
- [ ] Tentukan primary key dan strategi ID (identity/auto-increment atau ID yang dibuat aplikasi).
- [ ] Tentukan foreign key, index, unique constraint, dan aturan penghapusan relasi jika diperlukan.
- [ ] Tentukan kolom nullable dengan benar.
- [ ] Jalankan migration pada database development.
- [ ] Generate atau perbarui SeaORM entity.
- [ ] Verifikasi nama kolom, tipe data, dan relasi entity.
- [ ] Uji migration pada database kosong dan skenario upgrade yang relevan.

Catatan:
- Kolom database nullable umumnya direpresentasikan sebagai `Option<T>` pada entity.
- Jangan menganggap `auto_increment = false` akan menghasilkan ID secara otomatis.
- Jangan menyimpan password, API key, token, atau rahasia dalam bentuk plaintext.

### Tahap C — DTO (`src/dtos/dto_<feature>.rs`)

Siapkan DTO sesuai kebutuhan:

- [ ] `Create<Feature>Dto`
- [ ] `Update<Feature>Dto`
- [ ] `<Feature>` response DTO
- [ ] `ResponseOutput`
- [ ] `ResponseUpdateOutput` bila diperlukan
- [ ] `PaginatedOutput`
- [ ] `PaginationMeta`
- [ ] `QueryParams`
- [ ] DTO Redis hanya jika benar-benar digunakan

Derive yang umum digunakan:

```rust
#[derive(Debug, serde::Serialize, serde::Deserialize, validator::Validate, utoipa::ToSchema)]
```

Gunakan hanya derive yang diperlukan oleh DTO tersebut. Untuk query params, gunakan `Deserialize`, `ToSchema`, dan `IntoParams` sesuai kebutuhan.

Prinsip:
- Jangan mengembalikan password, hash password, API key rahasia, atau data internal.
- Jangan menerima `id` dari client jika ID dibuat database.
- Untuk update parsial, tentukan perilaku field yang tidak dikirim dan field bernilai `null`.
- Validasi harus sesuai dengan aturan bisnis, bukan hanya panjang minimum.
- Jangan mengandalkan validasi DTO sebagai pengganti otorisasi.

### Tahap D — Repository (`src/repositories/<feature>_repository.rs`)

Repository bertanggung jawab atas akses database. Tambahkan operasi yang dibutuhkan, misalnya:

- [ ] `create_<feature>`
- [ ] `get_by_id`
- [ ] `get_all_<features>` dengan search/sort/pagination bila diperlukan
- [ ] `update_<feature>`
- [ ] `delete_<feature>`
- [ ] query khusus feature bila diperlukan

Pola umum:

```rust
use sea_orm::{
    ActiveModelTrait, ActiveValue, DatabaseConnection,
    EntityTrait,
};

pub struct FeatureRepository;

impl FeatureRepository {
    // Implementasi query database berada di sini.
}
```

Checklist repository:
- [ ] Gunakan parameter binding/query builder SeaORM, bukan menyusun SQL dari input pengguna.
- [ ] Tangani record tidak ditemukan secara konsisten.
- [ ] Validasi `page`, `page_size`, dan kolom sorting yang diizinkan.
- [ ] Jangan menerima nama kolom sorting bebas dari request.
- [ ] Gunakan transaksi jika satu operasi mengubah beberapa tabel yang harus konsisten.
- [ ] Hindari logging data rahasia.
- [ ] Pastikan filter berdasarkan pemilik/tenant diterapkan jika diperlukan.

### Tahap E — Service (`src/services/<feature>_service.rs`)

Service berisi aturan bisnis, validasi, dan pemetaan error.

- [ ] Buat enum error feature, misalnya `FeatureError`.
- [ ] Validasi payload dengan `Validate::validate()`.
- [ ] Panggil repository.
- [ ] Bedakan validation, not found, conflict, forbidden, dan internal error bila diperlukan.
- [ ] Tambahkan logging yang aman.
- [ ] Tambahkan logika Redis/cache hanya bila dibutuhkan.
- [ ] Invalidasi cache setelah create/update/delete jika cache terkait digunakan.

Pola error yang umum:

```rust
#[derive(Debug)]
pub enum FeatureError {
    Validation(String),
    NotFound(String),
    Conflict(String),
    Forbidden(String),
    Internal(String),
}
```

Sesuaikan varian dengan kebutuhan feature. Jangan memetakan semua error database menjadi `NotFound`.

### Tahap F — Handler (`src/handlers/<feature>_handler.rs`)

Handler menghubungkan request HTTP ke service.

- [ ] Buat handler create jika diperlukan.
- [ ] Buat handler list/detail jika diperlukan.
- [ ] Buat handler update/delete jika diperlukan.
- [ ] Ekstrak state menggunakan `State<AppState>`.
- [ ] Gunakan `Path` untuk parameter path dan `Query` untuk query params.
- [ ] Validasi input atau pastikan validasi dilakukan oleh service.
- [ ] Kembalikan status HTTP yang sesuai.
- [ ] Dokumentasikan setiap endpoint dengan `#[utoipa::path(...)]`.
- [ ] Jangan mengembalikan detail internal database kepada client.
- [ ] Pastikan respons error konsisten dengan DTO response.

Contoh pemetaan status:

| Kondisi | Status HTTP |
|---|---:|
| Berhasil membuat resource | `201 Created` |
| Berhasil membaca/memperbarui/menghapus | `200 OK` atau `204 No Content` |
| Input tidak valid | `400 Bad Request` |
| Belum terautentikasi | `401 Unauthorized` |
| Tidak punya izin | `403 Forbidden` |
| Resource tidak ditemukan | `404 Not Found` |
| Konflik unique constraint | `409 Conflict` |
| Kesalahan internal | `500 Internal Server Error` |

Pilih status berdasarkan kontrak API proyek dan terapkan secara konsisten.

### Tahap G — Routes (`src/routes/<feature>_routes.rs`)

- [ ] Daftarkan route yang diperlukan.
- [ ] Terapkan authentication dan role guard yang sesuai.
- [ ] Terapkan concurrency/rate limiting jika diperlukan.
- [ ] Terapkan security headers.
- [ ] Konfigurasikan CORS sesuai domain frontend yang dipercaya.
- [ ] Hindari `allow_origin(Any)` untuk deployment production jika kredensial/cookie digunakan.
- [ ] Gabungkan routes ke router utama.
- [ ] Pastikan state aplikasi diberikan dengan benar.

Contoh endpoint CRUD:

| Method | Path | Kegunaan |
|---|---|---|
| `POST` | `/api/web/<feature>` | Membuat resource |
| `GET` | `/api/web/<feature>` | Daftar resource |
| `GET` | `/api/web/<feature>/{id}` | Detail resource |
| `PUT` atau `PATCH` | `/api/web/<feature>/{id}` | Memperbarui resource |
| `DELETE` | `/api/web/<feature>/{id}` | Menghapus resource |

Tambahkan hanya endpoint yang memang diimplementasikan.

### Tahap H — Registrasi modul

Periksa file `mod.rs` atau deklarasi modul terkait:

- [ ] Daftarkan DTO di `dtos/mod.rs`.
- [ ] Daftarkan repository di `repositories/mod.rs`.
- [ ] Daftarkan service di `services/mod.rs`.
- [ ] Daftarkan handler di `handlers/mod.rs`.
- [ ] Daftarkan routes di `routes/mod.rs` atau router utama.
- [ ] Pastikan path import konsisten dengan nama file sebenarnya.

### Tahap I — OpenAPI / Swagger

Perbarui definisi `ApiDoc`:

- [ ] Import handler feature.
- [ ] Tambahkan handler ke `paths(...)`.
- [ ] Tambahkan request/response DTO ke `components(schemas(...))`.
- [ ] Tambahkan tag feature di `tags(...)`.
- [ ] Pastikan parameter path/query terdokumentasi.
- [ ] Pastikan security scheme sesuai dengan autentikasi aktual.
- [ ] Pastikan contoh response dan status code sesuai implementasi.
- [ ] Periksa halaman Swagger UI atau dokumen OpenAPI yang dihasilkan.

Jangan mendaftarkan tipe yang tidak memiliki derive/schema yang dibutuhkan. Hindari mendokumentasikan security scheme global jika endpoint tertentu memang bersifat publik; gunakan konfigurasi security per endpoint sesuai kebutuhan.

### Tahap J — Redis/cache (opsional)

Tambahkan Redis hanya jika ada kebutuhan nyata:

- [ ] Tentukan key dan TTL.
- [ ] Tentukan bentuk serialisasi.
- [ ] Tangani cache miss.
- [ ] Tangani kegagalan Redis sesuai kebijakan aplikasi.
- [ ] Invalidasi atau perbarui cache setelah perubahan data.
- [ ] Hindari memasukkan rahasia ke cache atau log.
- [ ] Tentukan apakah data cache boleh stale dan berapa lama.

Jangan menambahkan parameter Redis ke semua layer secara otomatis jika feature tidak menggunakannya.

### Tahap K — Test integrasi (`tests/test.rs`)

**Setiap API baru wajib ditambahkan test-nya di `tests/test.rs`.** Ini bukan opsional: endpoint tanpa test dianggap belum selesai.

- [ ] Tambahkan path + method endpoint baru ke tabel endpoint guarded (`guarded_endpoints`)
  atau ke daftar endpoint public, sesuai router tempat endpoint didaftarkan.
- [ ] Test tanpa token untuk endpoint privat harus menghasilkan `401 Unauthorized`.
- [ ] Smoke test dengan token `OWNER` dan `SUPER_ADMIN` harus tidak menghasilkan `5xx`.
- [ ] Tambahkan test flow nyata: create sukses, create tidak valid, list/pagination,
  detail, update, delete, not found, dan otorisasi/role bila berlaku.
- [ ] Untuk endpoint multipart/file, tambahkan test upload, ganti, hapus, dan file invalid.
- [ ] Gunakan helper yang sudah ada (`call`, `call_success`, `call_multipart`,
  `request_public`, `find_in_list`, `extract_id`) dan suffix unik (`unique_suffix`).
- [ ] Jangan mengandalkan data seed; buat data uji sendiri dan bersihkan/ non-aktifkan setelahnya.
- [ ] Jalankan `cargo test --test test` hingga lulus sebelum menandai feature selesai.

Panduan singkat:

```bash
cargo run -p migration -- up   # pastikan migration sudah diterapkan
cargo run                      # server dev harus aktif (default :3030)
cargo test --test test -- --nocapture
```

Konfigurasi test dapat dioverride lewat environment: `TEST_BASE_URL`,
`PUBLIC_API_KEY`, dan `JWT_SECRET`.

---

## 4. Checklist Keamanan

- [ ] Semua endpoint privat memerlukan autentikasi.
- [ ] Role/permission diverifikasi di server.
- [ ] Kepemilikan data diverifikasi dari identitas terautentikasi, bukan dipercaya dari payload.
- [ ] Tidak ada mass assignment terhadap field sensitif.
- [ ] Password dan token tidak dikembalikan dalam response.
- [ ] Query sorting/filtering dibatasi ke field yang diizinkan.
- [ ] Input file, URL, atau gambar divalidasi jika feature menerimanya.
- [ ] Error internal tidak membocorkan query, credential, atau detail server.
- [ ] CORS dan security headers sesuai environment.
- [ ] Aksi sensitif memiliki audit log bila diperlukan.

---

## 5. Checklist Pengujian

### Build dan pemeriksaan kode

```bash
cargo fmt --all -- --check
cargo check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

Jalankan perintah yang sesuai dengan workspace dan konfigurasi proyek. Perbaiki error sebelum merge.

### Pengujian API

Seluruh pengujian API berada di `tests/test.rs`. Setiap endpoint baru wajib memiliki test di file tersebut (lihat Tahap K).

- [ ] Endpoint baru sudah terdaftar di tabel endpoint pada `tests/test.rs`.
- [ ] Create berhasil dengan payload valid.
- [ ] Create gagal dengan payload tidak valid.
- [ ] Duplikasi data menghasilkan error yang tepat jika ada unique constraint.
- [ ] List mengembalikan pagination yang benar.
- [ ] Search dan sorting bekerja sesuai kontrak.
- [ ] ID tidak valid/tidak ditemukan ditangani.
- [ ] Update hanya mengubah field yang diizinkan.
- [ ] Delete untuk ID yang tidak ada mengembalikan `404`.
- [ ] Pengguna tanpa izin ditolak.
- [ ] Pengguna tidak dapat membaca/mengubah resource milik pengguna lain.
- [ ] Perubahan cache benar jika Redis digunakan.
- [ ] Dokumentasi OpenAPI cocok dengan perilaku endpoint.

---

## 6. Urutan Implementasi yang Disarankan

Ikuti urutan ini agar dependency antar-layer lebih mudah diperiksa:

1. Rancang schema dan kontrak API.
2. Buat migration.
3. Generate/perbarui entity.
4. Buat DTO.
5. Implementasikan repository.
6. Implementasikan service dan error enum.
7. Implementasikan handler dan OpenAPI path.
8. Buat routes dan middleware.
9. Daftarkan modul dan integrasikan ke router utama.
10. Perbarui `ApiDoc`.
11. Tambahkan test endpoint baru di `tests/test.rs` (wajib).
12. Jalankan format, build, test, dan uji API.
13. Periksa keamanan, log, dan dokumentasi.

---

## 7. Template Permintaan untuk Membuat Feature Baru dengan AI

Salin prompt ini dan ganti bagian dalam tanda kurung:

> Buat feature baru bernama **`<FEATURE_NAME>`** pada proyek Trixora POS API menggunakan Rust, Axum, SeaORM, PostgreSQL, dan OpenAPI/Swagger.
>
> Ikuti pola arsitektur proyek yang sudah ada. Sebelum menulis kode, periksa struktur folder, entity, DTO, repository, service, handler, routes, `AppState`, middleware, dan `ApiDoc` yang relevan. Gunakan implementasi feature yang sudah ada sebagai acuan dan jangan mengarang nama field atau API yang belum diverifikasi.
>
> Kebutuhan feature:
> - Tujuan: `<TUJUAN_FEATURE>`
> - Field/schema: `<FIELD_DAN_RELASI>`
> - Endpoint: `<ENDPOINT_YANG_DIBUTUHKAN>`
> - Aturan akses: `<AUTH_ROLE_DAN_KEPEMILIKAN>`
> - Validasi bisnis: `<ATURAN_VALIDASI>`
> - Redis/cache: `<TIDAK_PERLU_ATAU_JELASKAN_KEBUTUHANNYA>`
>
> Implementasikan bagian yang diperlukan:
> 1. Migration dan entity bila schema berubah.
> 2. DTO request, response, validasi, pagination, dan query params bila diperlukan.
> 3. Repository dengan query SeaORM yang aman.
> 4. Service dengan validasi dan error handling konsisten.
> 5. Handler Axum dengan status HTTP yang tepat.
> 6. Routes dan middleware.
> 7. Registrasi modul dan integrasi ke router utama.
> 8. Registrasi paths, schemas, tags, dan security di `ApiDoc`.
> 9. Test integrasi di `tests/test.rs` untuk endpoint baru: daftarkan endpoint, test 401 tanpa token, smoke test OWNER/SUPER_ADMIN, serta flow CRUD/validasi/not found/otorisasi.
>
> Persyaratan:
> - Setiap API yang dibuat wajib disertai test di `tests/test.rs`.
> - Pertahankan konvensi nama dan struktur proyek yang sudah ada.
> - Jangan mengubah feature lain yang tidak terkait.
> - Jangan menggunakan placeholder yang tidak berfungsi.
> - Jangan menganggap ID otomatis jika schema tidak membuktikannya.
> - Jangan percaya `owner_id` dari request tanpa memeriksa identitas terautentikasi.
> - Tampilkan file lengkap yang dibuat/diubah dan jelaskan perubahan penting.
> - Jalankan atau berikan hasil pemeriksaan `cargo fmt`, `cargo check`, dan test jika environment memungkinkan.
> - Jika ada detail penting yang belum jelas, periksa kode yang tersedia terlebih dahulu; tanyakan hanya jika keputusan tidak dapat ditentukan dengan aman.

---

## 8. Definition of Done

Sebuah feature dianggap siap ketika:

- [ ] Implementasi sesuai arsitektur dan konvensi proyek.
- [ ] Schema dan entity sesuai.
- [ ] Validasi, error handling, dan otorisasi diterapkan.
- [ ] Routes terdaftar dan dapat diakses sesuai izin.
- [ ] OpenAPI/Swagger diperbarui.
- [ ] Setiap endpoint baru memiliki test di `tests/test.rs` dan `cargo test --test test` lulus.
- [ ] Build dan test lulus, atau kegagalan yang tersisa dijelaskan.
- [ ] Tidak ada placeholder, credential, atau data sensitif yang tidak semestinya.
- [ ] Perubahan terdokumentasi dan siap direview.

**Prinsip utama:** ikuti pola yang benar-benar ada di repository proyek, bukan sekadar menyalin contoh. Periksa signature service, entity, state, dan versi dependency sebelum menghubungkan setiap layer.
