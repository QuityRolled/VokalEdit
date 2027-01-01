//! Shared horizontal VokalEdit wordmark (square VE icon + "VokalEdit").
//!
//! The square icon stays for OS-level square spots (window/taskbar/exe icon);
//! every in-app brand spot uses this transparent banner at its native aspect.

use eframe::egui::{self, Context, TextureHandle, Vec2};

pub(crate) const BANNER_PNG: &[u8] =
    include_bytes!("../../assets/branding/vokaledit-banner.png");
/// Native pixel size of `vokaledit-banner.png` (513 x 136).
pub(crate) const BANNER_ASPECT: f32 = 513.0 / 136.0;

/// Size for the banner at `height`, keeping its native aspect ratio.
pub(crate) fn size_for_height(height: f32) -> Vec2 {
    Vec2::new(height * BANNER_ASPECT, height)
}

/// The banner as an egui image at `height`, keeping its native aspect ratio.
pub(crate) fn image(height: f32) -> egui::Image<'static> {
    egui::Image::new(egui::include_image!(
        "../../assets/branding/vokaledit-banner.png"
    ))
    .fit_to_exact_size(size_for_height(height))
}

/// The banner as a texture for painter-based drawing.
pub(crate) fn texture(ctx: &Context) -> TextureHandle {
    let id = egui::Id::new("vokaledit-banner-texture");
    if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let texture = match image::load_from_memory(BANNER_PNG) {
        Ok(image) => {
            let rgba = image.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            ctx.load_texture("vokaledit-banner", color, egui::TextureOptions::LINEAR)
        }
        Err(_) => ctx.load_texture(
            "vokaledit-banner",
            egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT]),
            egui::TextureOptions::LINEAR,
        ),
    };
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_keeps_native_aspect_ratio() {
        let size = size_for_height(20.0);
        assert_eq!(size.y, 20.0);
        assert!((size.x - 20.0 * 513.0 / 136.0).abs() < 0.001);
    }

    #[test]
    fn banner_png_matches_branding_ratio() {
        let image = image::load_from_memory(BANNER_PNG).expect("banner PNG decodes");
        let ratio = image.width() as f32 / image.height() as f32;
        assert!((ratio - BANNER_ASPECT).abs() < 0.001);
    }
}
