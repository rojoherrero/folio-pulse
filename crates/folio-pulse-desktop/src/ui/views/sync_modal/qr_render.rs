use egui::{Color32, ColorImage};
use qrcode::{Color, EcLevel, QrCode};

const QUIET_ZONE_MODULES: usize = 4;

/// Encodes `payload` into a crisp black-on-white `egui::ColorImage` with a 4-module white
/// quiet zone so mobile cameras scan reliably even on a dark-themed desktop UI.
pub fn build_qr_color_image(payload: &str) -> Result<ColorImage, String> {
    if payload.trim().is_empty() {
        return Err("QR payload cannot be empty".into());
    }
    let code = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M)
        .map_err(|e| format!("QR encode error: {e}"))?;
    let width = code.width();
    let total = width + QUIET_ZONE_MODULES * 2;
    let mut pixels = vec![Color32::WHITE; total * total];

    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == Color::Dark {
                let px = x + QUIET_ZONE_MODULES;
                let py = y + QUIET_ZONE_MODULES;
                pixels[py * total + px] = Color32::BLACK;
            }
        }
    }

    Ok(ColorImage {
        size: [total, total],
        pixels,
    })
}
