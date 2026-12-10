use serde::Serialize;
use utoipa::ToSchema;

// FaceDto tidak lagi dipakai untuk request (multipart)
// tapi tetap dipakai untuk response
#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
    pub is_real: bool,
}
// Untuk dokumentasi multipart di utoipa
#[derive(Debug, ToSchema)]
pub struct FaceUploadDto {
    /// File gambar (jpg/jpeg/png)
    #[schema(format = Binary, content_media_type = "image/jpeg, image/png")]
    pub file: String, // ✅ pakai String bukan Vec<u8> agar Swagger render sebagai file input
}
