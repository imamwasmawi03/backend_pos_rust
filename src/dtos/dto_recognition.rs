use serde::Serialize;
use utoipa::ToSchema;

/// Hanya untuk dokumentasi OpenAPI; handler tetap membaca `Multipart` langsung.
#[derive(ToSchema)]
pub struct FaceEnrollDto {
    /// ID pegawai
    pub employee_id: String,
    /// File gambar wajah
    #[schema(value_type = String, format = Binary)]
    pub image: Vec<u8>,
}

#[derive(ToSchema)]
pub struct FaceVerifyDto {
    /// ID pegawai
    pub employee_id: String,
    /// File gambar wajah yang akan dicocokkan
    #[schema(value_type = String, format = Binary)]
    pub image: Vec<u8>,
}

#[derive(Serialize, ToSchema)]
pub struct EnrollRes {
    pub success: bool,
    pub employee_id: String,
}

#[derive(Serialize, ToSchema)]
pub struct VerifyRes {
    pub matched: bool,
    pub similarity: f32,
    pub threshold: f32,
}
