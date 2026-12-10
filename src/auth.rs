//! Identitas user terautentikasi dan definisi role aplikasi.
//!
//! Lima role nyata: `SUPER_ADMIN`, `OWNER`, `MANAGER`, `CASHIER`, `EMPLOYEE`.
//! Semua perbandingan role **wajib** lewat [`Role`] (case-insensitive) supaya
//! tidak ada lagi string role liar yang tersebar di route/service.

use crate::{dtos::dto_app_state::AppState, middlewares::jwt};
use axum::{
    extract::FromRequestParts,
    http::{request::Parts, StatusCode},
};

/// Role aplikasi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Pemilik platform: akses lintas tenant.
    SuperAdmin,
    /// Pemilik toko: hanya toko miliknya.
    Owner,
    /// Manajer toko: toko tempat ia terdaftar sebagai karyawan.
    Manager,
    /// Kasir: transaksi POS toko tempat ia bekerja.
    Cashier,
    /// Karyawan non-kasir: akses operasional terbatas di toko tempat ia bekerja.
    Employee,
}

impl Role {
    /// Kode role yang disimpan di database / JWT.
    pub const ALL: [&'static str; 5] = ["SUPER_ADMIN", "OWNER", "MANAGER", "CASHIER", "EMPLOYEE"];

    /// Parsing case-insensitive (DB/JWT lama mungkin masih beda kapital).
    pub fn parse(raw: &str) -> Option<Self> {
        let value = raw.trim();
        for role in [
            Role::SuperAdmin,
            Role::Owner,
            Role::Manager,
            Role::Cashier,
            Role::Employee,
        ] {
            if value.eq_ignore_ascii_case(role.as_str()) {
                return Some(role);
            }
        }

        // Alias umum dari data lama agar tidak "role tak dikenal".
        if value.eq_ignore_ascii_case("CHASIER") || value.eq_ignore_ascii_case("KASIR") {
            return Some(Role::Cashier);
        }

        None
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::SuperAdmin => "SUPER_ADMIN",
            Role::Owner => "OWNER",
            Role::Manager => "MANAGER",
            Role::Cashier => "CASHIER",
            Role::Employee => "EMPLOYEE",
        }
    }

    /// Role yang boleh melihat seluruh data lintas toko.
    pub fn is_global(self) -> bool {
        matches!(self, Role::SuperAdmin)
    }

    /// Role yang mengelola seluruh toko miliknya sendiri (owner toko).
    pub fn is_owner(self) -> bool {
        matches!(self, Role::Owner)
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Identitas user terautentikasi yang diekstrak dari access token.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: i32,
    pub email: String,
    /// Role sesuai kode di [`Role::ALL`] (hasil normalisasi).
    pub role: String,
}

impl AuthUser {
    /// Role yang sudah diparse; `None` bila token berisi role tak dikenal.
    pub fn parsed_role(&self) -> Option<Role> {
        Role::parse(&self.role)
    }

    /// Batas kepemilikan data untuk query tingkat akun.
    ///
    /// - `SUPER_ADMIN` -> `None` (tanpa batas).
    /// - `OWNER` -> `Some(user_id)` (toko dengan `stores.owner_id = id`).
    /// - `MANAGER` / `CASHIER` / `EMPLOYEE` -> `None` di sini; pemanggil wajib
    ///   memakai [`crate::services::scope::resolve_store_scope`] karena mereka
    ///   bekerja atas toko tempat terdaftar di tabel `employees`.
    pub fn owner_scope(&self) -> Option<i32> {
        if self.is_global_scope() {
            None
        } else if self.is_owner() {
            Some(self.id)
        } else {
            None
        }
    }

    /// Role yang boleh melihat seluruh data (tanpa batas toko).
    pub fn is_global_scope(&self) -> bool {
        self.parsed_role().is_some_and(Role::is_global)
    }

    pub fn is_owner(&self) -> bool {
        self.parsed_role().is_some_and(Role::is_owner)
    }

    pub fn is_cashier(&self) -> bool {
        self.parsed_role() == Some(Role::Cashier)
    }

    pub fn is_manager(&self) -> bool {
        self.parsed_role() == Some(Role::Manager)
    }

    /// Manajer/OWNER/SUPER_ADMIN: boleh melihat data seluruh toko dalam
    /// lingkupnya (tidak dibatasi transaksi milik sendiri).
    pub fn can_view_all_store_data(&self) -> bool {
        matches!(
            self.parsed_role(),
            Some(Role::SuperAdmin) | Some(Role::Owner) | Some(Role::Manager)
        )
    }

    /// Cek apakah user boleh mengakses toko tertentu **tanpa** query DB.
    /// Hanya akurat untuk role global dan OWNER yang sudah divalidasi
    /// lewat filter `store_id`; role toko butuh verifikasi tambahan di service.
    pub fn scope_store_id(&self) -> Option<i32> {
        self.owner_scope()
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = StatusCode;
    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = jwt::extract_access_token(&parts.headers).ok_or(StatusCode::UNAUTHORIZED)?;
        let claims = jwt::decode_access_token(token)?;

        let id = claims
            .id
            .parse::<i32>()
            .map_err(|_| StatusCode::UNAUTHORIZED)?;

        // Role tak dikenal ditolak: lebih aman daripada dianggap "tanpa batas".
        let role = Role::parse(&claims.role).ok_or(StatusCode::FORBIDDEN)?;

        Ok(AuthUser {
            id,
            email: claims.email,
            role: role.as_str().to_string(),
        })
    }
}
