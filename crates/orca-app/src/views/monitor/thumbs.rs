use image::imageops::FilterType;
use image::ImageReader;
use std::collections::HashMap;
use std::io::Cursor;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

pub const THUMB_DECODE_W: u32 = 168;
pub const THUMB_DECODE_H: u32 = 116;
pub const SOCIAL_MEDIA_MAX_W: u32 = 640;
pub const SOCIAL_MEDIA_MAX_H: u32 = 420;
pub const MAX_THUMB_CACHE: usize = 96;
pub const MAX_CONCURRENT_THUMB_FETCHES: usize = 6;

pub type ThumbFetchOutcome = (String, Result<egui::ColorImage, String>);

/// Decode encoded image bytes and center-crop/resize into an `egui::ColorImage`.
pub fn decode_cover_thumbnail(
    bytes: &[u8],
    target_w: u32,
    target_h: u32,
) -> Result<egui::ColorImage, String> {
    if bytes.is_empty() || target_w == 0 || target_h == 0 {
        return Err("Empty image payload or zero target dimensions".to_string());
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed to inspect image format: {e}"))?;
    let decoded = reader
        .decode()
        .map_err(|e| format!("Failed to decode image: {e}"))?;
    if decoded.width() == 0 || decoded.height() == 0 {
        return Err("Decoded image has zero dimensions".to_string());
    }
    let cropped = decoded.resize_to_fill(target_w, target_h, FilterType::Triangle);
    let rgba = cropped.to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// Decode encoded image bytes and preserve original aspect ratio without upscaling or cropping.
pub fn decode_fit_image(
    bytes: &[u8],
    max_w: u32,
    max_h: u32,
) -> Result<egui::ColorImage, String> {
    if bytes.is_empty() || max_w == 0 || max_h == 0 {
        return Err("Empty image payload or zero max dimensions".to_string());
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed to inspect image format: {e}"))?;
    let decoded = reader
        .decode()
        .map_err(|e| format!("Failed to decode image: {e}"))?;
    if decoded.width() == 0 || decoded.height() == 0 {
        return Err("Decoded image has zero dimensions".to_string());
    }
    let fitted = if decoded.width() > max_w || decoded.height() > max_h {
        decoded.resize(max_w, max_h, FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = fitted.to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

fn is_supported_image_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

enum ThumbEntry {
    InFlight,
    Ready(egui::TextureHandle),
    Failed,
}

struct ThumbSlot {
    entry: ThumbEntry,
    last_used: u64,
}

pub struct NewsThumbCache {
    texture_prefix: &'static str,
    entries: HashMap<String, ThumbSlot>,
    seq: u64,
    max_entries: usize,
    max_concurrent: usize,
    tx: UnboundedSender<ThumbFetchOutcome>,
    rx: UnboundedReceiver<ThumbFetchOutcome>,
}

impl Default for NewsThumbCache {
    fn default() -> Self {
        Self::new()
    }
}

impl NewsThumbCache {
    pub fn new() -> Self {
        Self::with_limits(MAX_THUMB_CACHE, MAX_CONCURRENT_THUMB_FETCHES)
    }

    pub fn with_limits(max_entries: usize, max_concurrent: usize) -> Self {
        Self::with_prefix("news-thumb", max_entries, max_concurrent)
    }

    pub fn with_prefix(
        texture_prefix: &'static str,
        max_entries: usize,
        max_concurrent: usize,
    ) -> Self {
        let (tx, rx) = unbounded_channel();
        Self {
            texture_prefix,
            entries: HashMap::new(),
            seq: 0,
            max_entries: max_entries.max(1),
            max_concurrent: max_concurrent.max(1),
            tx,
            rx,
        }
    }

    pub fn sender(&self) -> UnboundedSender<ThumbFetchOutcome> {
        self.tx.clone()
    }

    fn bump_seq(&mut self) -> u64 {
        self.seq = self.seq.saturating_add(1);
        self.seq
    }

    fn in_flight_count(&self) -> usize {
        self.entries
            .values()
            .filter(|slot| matches!(slot.entry, ThumbEntry::InFlight))
            .count()
    }

    fn evict_if_needed(&mut self) {
        while self.entries.len() > self.max_entries {
            let Some(oldest_key) = self
                .entries
                .iter()
                .filter(|(_, slot)| !matches!(slot.entry, ThumbEntry::InFlight))
                .min_by_key(|(_, slot)| slot.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest_key);
        }
    }

    pub fn texture_for(&mut self, url: &str) -> Option<&egui::TextureHandle> {
        let key = url.trim();
        let next_seq = self.seq.saturating_add(1);
        let slot = self.entries.get_mut(key)?;
        match &slot.entry {
            ThumbEntry::Ready(_) => {
                self.seq = next_seq;
                slot.last_used = next_seq;
                if let ThumbEntry::Ready(handle) = &slot.entry {
                    Some(handle)
                } else {
                    None
                }
            }
            ThumbEntry::InFlight | ThumbEntry::Failed => None,
        }
    }

    pub fn request_missing<'a>(&mut self, urls: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut to_fetch = Vec::new();
        let mut in_flight = self.in_flight_count();
        for raw in urls {
            if in_flight >= self.max_concurrent {
                break;
            }
            let url = raw.trim();
            if !is_supported_image_url(url) || self.entries.contains_key(url) {
                continue;
            }
            let seq = self.bump_seq();
            self.entries.insert(
                url.to_string(),
                ThumbSlot {
                    entry: ThumbEntry::InFlight,
                    last_used: seq,
                },
            );
            to_fetch.push(url.to_string());
            in_flight += 1;
            self.evict_if_needed();
        }
        to_fetch
    }

    pub fn poll_uploads(&mut self, ctx: &egui::Context) {
        while let Ok((url, outcome)) = self.rx.try_recv() {
            let seq = self.bump_seq();
            let entry = match outcome {
                Ok(color_image) => {
                    let tex = ctx.load_texture(
                        format!("{}:{url}", self.texture_prefix),
                        color_image,
                        egui::TextureOptions::LINEAR,
                    );
                    ThumbEntry::Ready(tex)
                }
                Err(_) => ThumbEntry::Failed,
            };
            self.entries.insert(url, ThumbSlot { entry, last_used: seq });
            self.evict_if_needed();
        }
    }

    pub fn clear_failed(&mut self) {
        self.entries
            .retain(|_, slot| !matches!(slot.entry, ThumbEntry::Failed));
    }

    pub fn is_in_flight(&self, url: &str) -> bool {
        matches!(
            self.entries.get(url.trim()).map(|s| &s.entry),
            Some(ThumbEntry::InFlight)
        )
    }

    pub fn is_failed(&self, url: &str) -> bool {
        matches!(
            self.entries.get(url.trim()).map(|s| &s.entry),
            Some(ThumbEntry::Failed)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    fn encode_test_png(w: u32, h: u32) -> Vec<u8> {
        let mut img = RgbaImage::new(w, h);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255]);
        }
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, ImageFormat::Png)
            .expect("encode png");
        out.into_inner()
    }

    #[test]
    fn decode_cover_thumbnail_crops_and_resizes_valid_png_and_rejects_corrupt_bytes() {
        let png = encode_test_png(320, 120);
        let color = decode_cover_thumbnail(&png, THUMB_DECODE_W, THUMB_DECODE_H)
            .expect("valid png should decode and crop");
        assert_eq!(color.size, [THUMB_DECODE_W as usize, THUMB_DECODE_H as usize]);
        assert_eq!(
            color.pixels.len(),
            THUMB_DECODE_W as usize * THUMB_DECODE_H as usize
        );

        let err = decode_cover_thumbnail(b"<html>not an image</html>", THUMB_DECODE_W, THUMB_DECODE_H)
            .expect_err("corrupt payload must fail");
        assert!(!err.is_empty());
    }

    #[test]
    fn news_thumb_cache_bounds_concurrency_evicts_old_entries_and_transitions_state() {
        let ctx = egui::Context::default();
        let mut cache = NewsThumbCache::with_limits(2, 2);

        let queued = cache.request_missing([
            "ftp://ignored.example/a.png",
            "http://example.com/1.png",
            "https://example.com/1.png",
            "https://example.com/2.png",
            "https://example.com/3.png",
        ]);
        assert_eq!(
            queued,
            vec![
                "http://example.com/1.png".to_string(),
                "https://example.com/1.png".to_string(),
            ]
        );
        assert!(cache.is_in_flight("http://example.com/1.png"));
        assert!(cache.is_in_flight("https://example.com/1.png"));
        assert!(cache.request_missing(["https://example.com/2.png"]).is_empty());

        let tx = cache.sender();
        let valid_img = egui::ColorImage::new([4, 4], vec![egui::Color32::RED; 16]);
        tx.send(("http://example.com/1.png".to_string(), Ok(valid_img)))
            .unwrap();
        tx.send((
            "https://example.com/1.png".to_string(),
            Err("404".to_string()),
        ))
        .unwrap();

        cache.poll_uploads(&ctx);
        assert!(cache.texture_for("http://example.com/1.png").is_some());
        assert!(cache.is_failed("https://example.com/1.png"));

        // Bumping 1.png makes https://example.com/1.png oldest for LRU eviction.
        assert!(cache.texture_for("http://example.com/1.png").is_some());

        let next = cache.request_missing(["https://example.com/2.png"]);
        assert_eq!(next, vec!["https://example.com/2.png".to_string()]);
        assert_eq!(cache.entries.len(), 2);
        assert!(!cache.entries.contains_key("https://example.com/1.png"));
    }

    #[test]
    fn clear_failed_retries_only_failed_entries_while_preserving_ready() {
        let ctx = egui::Context::default();
        let mut cache = NewsThumbCache::with_limits(4, 4);
        let queued = cache.request_missing([
            "https://example.com/ok.png",
            "https://example.com/err.png",
        ]);
        assert_eq!(queued.len(), 2);

        let tx = cache.sender();
        let valid_img = egui::ColorImage::new([4, 4], vec![egui::Color32::GREEN; 16]);
        tx.send(("https://example.com/ok.png".to_string(), Ok(valid_img)))
            .unwrap();
        tx.send((
            "https://example.com/err.png".to_string(),
            Err("timeout".to_string()),
        ))
        .unwrap();
        cache.poll_uploads(&ctx);

        assert!(cache.texture_for("https://example.com/ok.png").is_some());
        assert!(cache.is_failed("https://example.com/err.png"));
        assert!(cache
            .request_missing(["https://example.com/err.png"])
            .is_empty());

        cache.clear_failed();
        assert!(cache.texture_for("https://example.com/ok.png").is_some());
        assert!(!cache.is_failed("https://example.com/err.png"));
        assert_eq!(
            cache.request_missing(["https://example.com/err.png"]),
            vec!["https://example.com/err.png".to_string()]
        );
    }

    #[test]
    fn decode_fit_image_preserves_aspect_ratio_without_upscaling_or_cropping() {
        let wide = encode_test_png(1200, 600);
        let wide_fit = decode_fit_image(&wide, SOCIAL_MEDIA_MAX_W, SOCIAL_MEDIA_MAX_H)
            .expect("wide image should fit cleanly");
        assert_eq!(wide_fit.size, [640, 320]);

        let tall = encode_test_png(400, 800);
        let tall_fit = decode_fit_image(&tall, SOCIAL_MEDIA_MAX_W, SOCIAL_MEDIA_MAX_H)
            .expect("tall image should fit cleanly");
        assert_eq!(tall_fit.size, [210, 420]);

        let small = encode_test_png(200, 100);
        let small_fit = decode_fit_image(&small, SOCIAL_MEDIA_MAX_W, SOCIAL_MEDIA_MAX_H)
            .expect("small image should preserve original size");
        assert_eq!(small_fit.size, [200, 100]);
    }
}
