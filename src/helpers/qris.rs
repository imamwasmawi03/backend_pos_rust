//! Utilitas QRIS (EMVCo QR Code).
//!
//! Alur:
//! 1. Gambar QRIS statis yang diunggah owner di-decode menjadi payload EMVCo.
//! 2. Saat pesanan WhatsApp dibuat, nominal pesanan disisipkan ke field `54`
//!    (transaction amount) dan `01` diubah menjadi `12` (dynamic).
//! 3. CRC16 (tag `63`) dihitung ulang, lalu payload di-render menjadi gambar
//!    QR baru untuk dikirim ke pelanggan.
//!
//! Semua fungsi di sini murni (tanpa I/O database) agar mudah diuji.

use rust_decimal::Decimal;

/// CRC-16/CCITT-FALSE (poly 0x1021, init 0xFFFF, tanpa refleksi).
pub fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for byte in data {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Parse payload EMVCo menjadi pasangan `(tag, value)`.
pub fn parse_tlv(payload: &str) -> Result<Vec<(String, String)>, String> {
    let mut fields = Vec::new();
    let mut position = 0usize;

    while position < payload.len() {
        let header_end = position
            .checked_add(4)
            .ok_or_else(|| "Payload QRIS tidak valid".to_string())?;
        if header_end > payload.len() {
            return Err("Payload QRIS terpotong".to_string());
        }

        let tag = payload
            .get(position..position + 2)
            .ok_or_else(|| "Tag QRIS tidak valid".to_string())?;
        let length_text = payload
            .get(position + 2..header_end)
            .ok_or_else(|| "Panjang QRIS tidak valid".to_string())?;
        let length = length_text
            .parse::<usize>()
            .map_err(|_| format!("Panjang field {tag} tidak valid"))?;

        let value_start = header_end;
        let value_end = value_start
            .checked_add(length)
            .ok_or_else(|| "Payload QRIS tidak valid".to_string())?;
        if value_end > payload.len() {
            return Err(format!("Nilai field {tag} terpotong"));
        }

        let value = payload
            .get(value_start..value_end)
            .ok_or_else(|| format!("Nilai field {tag} tidak valid"))?;
        fields.push((tag.to_string(), value.to_string()));
        position = value_end;
    }

    Ok(fields)
}

fn field<'a>(fields: &'a [(String, String)], tag: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(key, _)| key == tag)
        .map(|(_, value)| value.as_str())
}

/// Validasi payload QRIS statis: format EMVCo, negara Indonesia, dan CRC benar.
pub fn validate_static(payload: &str) -> Result<(), String> {
    let payload = payload.trim();

    if payload.len() < 8 {
        return Err("Payload QRIS terlalu pendek".to_string());
    }
    if !payload.starts_with("000201") {
        return Err("Gambar bukan QRIS (format EMVCo tidak dikenali)".to_string());
    }

    let fields = parse_tlv(payload)?;

    if field(&fields, "00") != Some("01") {
        return Err("Gambar bukan QRIS (payload format tidak valid)".to_string());
    }
    if field(&fields, "58") != Some("ID") {
        return Err("Gambar bukan QRIS Indonesia (country code bukan ID)".to_string());
    }
    if !fields.iter().any(|(tag, _)| tag == "63") {
        return Err("CRC QRIS tidak ditemukan".to_string());
    }

    let crc_start = payload.len() - 4;
    if payload.get(crc_start - 4..crc_start) != Some("6304") {
        return Err("Struktur CRC QRIS tidak valid".to_string());
    }
    let expected = payload
        .get(crc_start..)
        .ok_or_else(|| "CRC QRIS tidak valid".to_string())?;
    let actual = format!("{:04X}", crc16_ccitt_false(payload[..crc_start].as_bytes()));
    if !expected.eq_ignore_ascii_case(&actual) {
        return Err("CRC QRIS tidak valid".to_string());
    }

    Ok(())
}

/// Nama merchant (tag `59`) bila tersedia.
pub fn merchant_name(payload: &str) -> Option<String> {
    let fields = parse_tlv(payload.trim()).ok()?;
    field(&fields, "59").map(|value| value.trim().to_string())
}

/// Buat payload QRIS dinamis dengan nominal tertentu.
///
/// Tag `01` diubah menjadi `12` (dynamic), tag `54` diisi nominal rupiah, dan
/// tag `63` (CRC) dihitung ulang. Tag `55` (tip) dibuang agar nominal yang
/// dikirim dianggap final.
pub fn build_dynamic_payload(static_payload: &str, amount: Decimal) -> Result<String, String> {
    validate_static(static_payload)?;

    if amount <= Decimal::ZERO {
        return Err("Nominal QRIS harus lebih dari nol".to_string());
    }

    let amount_text = amount.round_dp(0).to_string();
    let fields = parse_tlv(static_payload.trim())?;

    let mut ordered = std::collections::BTreeMap::<String, String>::new();
    for (tag, value) in fields {
        // Dibangun ulang di bawah / tidak diperlukan pada QR dinamis.
        if matches!(tag.as_str(), "01" | "54" | "55" | "63") {
            continue;
        }
        ordered.insert(tag, value);
    }
    ordered.insert("01".to_string(), "12".to_string());
    ordered.insert("54".to_string(), amount_text);

    let mut payload = String::new();
    for (tag, value) in ordered {
        if value.len() > 99 {
            return Err(format!("Nilai field {tag} terlalu panjang untuk QRIS"));
        }
        payload.push_str(&tag);
        payload.push_str(&format!("{:02}", value.len()));
        payload.push_str(&value);
    }

    payload.push_str("6304");
    let crc = crc16_ccitt_false(payload.as_bytes());
    payload.push_str(&format!("{crc:04X}"));

    Ok(payload)
}

/// Render payload QRIS menjadi PNG (Luma 8-bit) untuk dikirim via WhatsApp.
pub fn render_qr_png(payload: &str) -> Result<Vec<u8>, String> {
    let code = qrcode::QrCode::new(payload.as_bytes())
        .map_err(|error| format!("Gagal membuat QR: {error}"))?;

    let image = code
        .render::<image::Luma<u8>>()
        .min_dimensions(640, 640)
        .build();

    let mut buffer = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(image)
        .write_to(&mut buffer, image::ImageFormat::Png)
        .map_err(|error| format!("Gagal menulis gambar QR: {error}"))?;

    Ok(buffer.into_inner())
}

/// Decode kode QR dari bytes gambar (JPG/PNG) menjadi string payload.
pub fn decode_image(bytes: &[u8]) -> Result<String, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|error| format!("Gambar QRIS tidak bisa dibaca: {error}"))?;

    let mut prepared = rqrr::PreparedImage::prepare(image.to_luma8());
    let grids = prepared.detect_grids();

    for grid in grids {
        if let Ok((_metadata, content)) = grid.decode() {
            let content = content.trim().to_string();
            if !content.is_empty() {
                return Ok(content);
            }
        }
    }

    Err("Kode QRIS tidak terdeteksi pada gambar".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tlv(tag: &str, value: &str) -> String {
        format!("{tag}{:02}{value}", value.len())
    }

    fn with_crc(mut body: String) -> String {
        body.push_str("6304");
        let crc = crc16_ccitt_false(body.as_bytes());
        body.push_str(&format!("{crc:04X}"));
        body
    }

    fn sample_static() -> String {
        let mut body = String::new();
        body.push_str(&tlv("00", "01"));
        body.push_str(&tlv("01", "11"));
        body.push_str(&tlv("52", "5411"));
        body.push_str(&tlv("53", "360"));
        body.push_str(&tlv("58", "ID"));
        body.push_str(&tlv("59", "Toko Contoh"));
        body.push_str(&tlv("60", "Jakarta"));
        with_crc(body)
    }

    #[test]
    fn parses_and_validates_static_payload() {
        let payload = sample_static();
        validate_static(&payload).expect("payload statis harus valid");
        assert_eq!(merchant_name(&payload).as_deref(), Some("Toko Contoh"));
    }

    #[test]
    fn rejects_non_qris_payload() {
        assert!(validate_static("halo").is_err());
        assert!(validate_static("0002010102115802US6304ABCD").is_err());
    }

    #[test]
    fn builds_dynamic_payload_with_amount_and_valid_crc() {
        let dynamic = build_dynamic_payload(&sample_static(), Decimal::from(15000))
            .expect("payload dinamis harus terbentuk");

        let fields = parse_tlv(&dynamic).expect("payload dinamis harus bisa di-parse");
        assert_eq!(field(&fields, "01"), Some("12"));
        assert_eq!(field(&fields, "54"), Some("15000"));
        assert_eq!(fields.last().map(|(tag, _)| tag.as_str()), Some("63"));

        let crc_start = dynamic.len() - 4;
        let expected = format!("{:04X}", crc16_ccitt_false(dynamic[..crc_start].as_bytes()));
        assert_eq!(&dynamic[crc_start..], expected);
    }

    #[test]
    fn renders_and_decodes_qr_png() {
        let payload = "0002010102125802ID5913Toko Contoh6304ABCD";
        let png = render_qr_png(payload).expect("PNG harus terbentuk");
        assert!(png.starts_with(&[0x89, 0x50, 0x4E, 0x47]));
        assert_eq!(decode_image(&png).expect("QR harus terbaca"), payload);
    }
}
