use crate::{
    motion::Tile,
    profile::{Entry, Profile},
    shell::Window,
    surface,
};
use image::{
    imageops::{resize, FilterType},
    RgbaImage,
};
use std::collections::{BTreeMap, HashMap};

// All working surfaces use premultiplied BGRA for UpdateLayeredWindow.
pub(crate) fn premultiply(image: &mut RgbaImage) {
    for p in image.pixels_mut() {
        let a = p[3] as u16;
        for v in &mut p.0[..3] {
            *v = ((*v as u16 * a + 127) / 255) as u8;
        }
    }
}
pub fn custom_png(path: &str) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::open(path).ok()?;
    reader.set_format(image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader.decode().ok()?.to_rgba8();
    if img.width() != img.height() || img.width() < 16 {
        return None;
    }
    for p in img.pixels_mut() {
        p.0.swap(0, 2)
    }
    premultiply(&mut img);
    if img.width() > 512 {
        img = resize(&img, 512, 512, FilterType::Lanczos3)
    }
    Some(img)
}
#[test]
fn png_read_validates_geometry_and_keeps_alpha() {
    let file = std::env::temp_dir().join(format!("quaydock-{}-test-icon.png", std::process::id()));
    let path = file.to_string_lossy();
    let raw = image::Rgba([255, 0, 0, 128]);
    RgbaImage::from_pixel(32, 32, raw).save(&file).unwrap();
    let icon = custom_png(&path).unwrap();
    assert_eq!(icon.get_pixel(0, 0).0, [0, 0, 128, 128]);
    RgbaImage::from_pixel(32, 16, raw).save(&file).unwrap();
    assert!(custom_png(&path).is_none());
    std::fs::remove_file(&file).unwrap();
    assert!(custom_png(&path).is_none());
}
fn tile(text: &str, full: bool) -> RgbaImage {
    let bin = text == "\u{e74d}";
    let mut font = surface::Surface::new(192, 208).ok();
    let glyph = font.as_mut().map(|f| {
        f.text_mask(
            text,
            148,
            if bin {
                "Segoe Fluent Icons"
            } else {
                "Segoe UI Semibold"
            },
        )
    });
    let hue = text.chars().next().unwrap_or('?') as u32;
    RgbaImage::from_fn(256, 256, |x, y| {
        let dx = ((x as f32 - 127.5).abs() - 72.).max(0.);
        let dy = ((y as f32 - 127.5).abs() - 72.).max(0.);
        let a = (48. - dx.hypot(dy)).clamp(0., 1.);
        let mut k = 0.;
        if (74..256).contains(&x) && (24..232).contains(&y) {
            if let Some(g) = &glyph {
                k = g[((y - 24) * 192 + x - 74) as usize] as f32 / 255.;
            }
        }
        let base = if full {
            [32., 90., 226.]
        } else {
            [
                144. + (hue % 60) as f32,
                72. + (hue * 7 % 78) as f32,
                45. + (hue * 31 % 80) as f32,
            ]
        };
        let shade = 1.1 - y as f32 / 860.;
        let mut pixel = [0; 4];
        for i in 0..3 {
            pixel[i] = ((base[i] * shade * (1. - k) + 255. * k) * a) as u8
        }
        pixel[3] = (255. * a) as u8;
        image::Rgba(pixel)
    })
}
pub(crate) fn icon(e: &Entry) -> RgbaImage {
    if let Some(img) = e.icon_path.as_deref().and_then(custom_png) {
        return img;
    }
    if e.key == "trash" {
        return tile("\u{e74d}", false);
    }
    if !e.pwa()
        && e.key != "chatgpt"
        && (e.key == "finder" || std::path::Path::new(&e.target).is_file())
    {
        if let Some(img) = surface::system_icon(&e.target) {
            return img;
        }
    }
    let letter = e
        .label
        .trim()
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .next()
        .unwrap_or('?');
    tile(&letter.to_string(), false)
}
fn neutral(dark: bool, alpha: u8) -> image::Rgba<u8> {
    let c = if dark { alpha } else { alpha / 6 };
    image::Rgba([c, c, c, alpha])
}
pub(crate) fn blit(dst: &mut RgbaImage, img: &RgbaImage, x: i32, y: i32, opacity: u8) {
    let (w, h) = (dst.width() as i32, dst.height() as i32);
    let left = x.max(0);
    let right = (x + img.width() as i32).min(w);
    if right <= left {
        return;
    }
    let data: &mut [u8] = dst;
    for row in y.max(0)..(y + img.height() as i32).min(h) {
        let i = ((row * w + left) * 4) as usize;
        let j = (((row - y) * img.width() as i32 + left - x) * 4) as usize;
        let len = ((right - left) * 4) as usize;
        let dst_pixels = data[i..i + len].as_chunks_mut::<4>().0;
        let src_pixels = img.as_raw()[j..j + len].as_chunks::<4>().0;
        for (to, src) in dst_pixels.iter_mut().zip(src_pixels) {
            if src[3] == 0 {
                continue;
            }
            let a = (src[3] as u32 * opacity as u32 + 127) / 255;
            for k in 0..4 {
                to[k] = ((src[k] as u32 * opacity as u32 + to[k] as u32 * (255 - a) + 127) / 255)
                    .min(255) as u8;
            }
        }
    }
}
pub struct Skin {
    sources: HashMap<String, RgbaImage>,
    sizes: HashMap<(String, u32), RgbaImage>,
    labels: HashMap<String, RgbaImage>,
    previews: HashMap<String, String>,
    full: RgbaImage,
    bg: Option<((i32, i32, bool, i32), RgbaImage)>,
    pub bin_full: bool,
}
pub struct Frame<'a> {
    pub p: &'a Profile,
    pub items: &'a [Entry],
    pub row: &'a [Tile],
    pub groups: &'a BTreeMap<String, Vec<Window>>,
    pub scale: f32,
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    pub jump: Option<(usize, f32)>,
    pub drag: Option<(usize, f32)>,
}
impl Skin {
    pub fn new() -> Self {
        Self {
            sources: HashMap::new(),
            sizes: HashMap::new(),
            labels: HashMap::new(),
            previews: HashMap::new(),
            full: tile("\u{e74d}", true),
            bg: None,
            bin_full: false,
        }
    }
    pub(crate) fn background(&mut self, w: i32, h: i32, p: &Profile) -> &RgbaImage {
        let key = (w, h, p.dark, p.opacity);
        if self.bg.as_ref().map(|a| a.0) != Some(key) {
            let radius = (h as f32 * 0.31).min(w as f32 * 0.5);
            let output = RgbaImage::from_fn(w as u32, h as u32, |x, y| {
                let dx = (radius - (x as i32).min(w - 1 - x as i32) as f32 - 0.5).max(0.);
                let dy = (radius - (y as i32).min(h - 1 - y as i32) as f32 - 0.5).max(0.);
                let dist = radius - dx.hypot(dy);
                let rim = (1.35 - dist).clamp(0., 1.);
                let alpha =
                    (dist + 0.5).clamp(0., 1.) * (p.opacity as f32 * 0.01 + rim * 0.18).min(1.);
                let light = 1. - y as f32 / h as f32;
                let base = if p.dark {
                    30. + light * 17. + rim * 74.
                } else {
                    219. + light * 21. + rim * 8.
                };
                image::Rgba([
                    ((base + 6.) * alpha) as u8,
                    ((base + 3.) * alpha) as u8,
                    (base * alpha) as u8,
                    (255. * alpha) as u8,
                ])
            });
            self.bg = Some((key, output));
        }
        &self.bg.as_ref().unwrap().1
    }
    pub fn invalidate_icon(&mut self, key: &str) {
        self.sizes.retain(|(k, _), _| k != key);
        self.sources.remove(key);
        self.previews.remove(key);
    }
    pub fn preview_icon(&mut self, e: &Entry) -> String {
        use base64::Engine;
        if e.divider() {
            return String::new();
        }
        if let Some(data) = self.previews.get(&e.key) {
            return data.clone();
        }
        if self.previews.len() > 150 {
            self.previews.clear()
        }
        let src = self.sources.entry(e.key.clone()).or_insert_with(|| icon(e));
        let mut img = resize(src, 96, 96, FilterType::Lanczos3);
        for p in img.pixels_mut() {
            p.0.swap(0, 2);
            let a = p[3] as u32;
            for v in &mut p.0[..3] {
                *v = (*v as u32 * 255).checked_div(a).unwrap_or(0).min(255) as u8
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        if img.write_to(&mut out, image::ImageFormat::Png).is_err() {
            return String::new();
        }
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(out.into_inner())
        );
        self.previews.insert(e.key.clone(), url.clone());
        url
    }
    pub fn draw(&mut self, s: &mut RgbaImage, frame: Frame<'_>) {
        let Frame {
            p,
            items,
            row,
            groups,
            scale,
            hover,
            pressed,
            jump,
            drag,
        } = frame;
        let bytes: &mut [u8] = s;
        bytes.fill(0);
        if row.is_empty() {
            return;
        }
        let mid = s.width() as f32 * 0.5;
        let base = p.size as f32 * scale;
        let bottom = s.height() as f32 - 2.;
        let baseline = bottom - 15. * scale;
        let left = mid + row[0].center - row[0].width * 0.5 - 16. * scale;
        let w = ((mid - left) * 2.).round() as i32;
        let h = (base + 23. * scale).round() as i32;
        blit(
            s,
            self.background(w, h, p),
            left.round() as i32,
            bottom as i32 - h,
            255,
        );
        if self.sizes.len() > 620 {
            self.sizes.clear()
        }
        if self.sources.len() > 100 {
            self.sources
                .retain(|key, _| items.iter().any(|e| &e.key == key))
        }
        if self.labels.len() > 120 {
            self.labels.clear()
        }
        for (i, (item, t)) in items.iter().zip(row).enumerate() {
            let x = mid + t.center;
            if item.divider() {
                let delimiter = self
                    .sizes
                    .entry((format!("divider{}", p.dark), base as u32))
                    .or_insert_with(|| {
                        RgbaImage::from_pixel(
                            scale.round().max(1.) as u32,
                            (base * 0.73).max(1.) as u32,
                            neutral(p.dark, 94),
                        )
                    });
                blit(s, delimiter, x as i32, (baseline - base * 0.86) as i32, 255);
                continue;
            }
            let side = t.width.round().max(1.) as u32;
            let offset = jump.filter(|&(n, _)| n == i).map_or(0., |(_, y)| y * scale);
            let full = item.key == "trash" && self.bin_full && item.icon_path.is_none();
            let key = if full {
                "trash-full".into()
            } else {
                item.key.clone()
            };
            let source = if full {
                &self.full
            } else {
                self.sources
                    .entry(key.clone())
                    .or_insert_with(|| icon(item))
            };
            let sprite = self
                .sizes
                .entry((key, side))
                .or_insert_with(|| resize(source, side, side, FilterType::CatmullRom));
            let tx = (x - side as f32 * 0.5).round() as i32;
            let ty = (baseline - offset).round() as i32 - side as i32;
            let moving = drag.filter(|(index, _)| *index == i);
            blit(
                s,
                sprite,
                tx,
                ty,
                if moving.is_some() {
                    55
                } else if pressed == Some(i) {
                    175
                } else {
                    255
                },
            );
            if let Some((_, dx)) = moving {
                blit(s, sprite, (mid + dx - side as f32 / 2.) as i32, ty - 8, 255);
            }
            if groups.contains_key(&item.key) {
                let size = (4. * scale).round().max(2.) as u32;
                let dot = self
                    .sizes
                    .entry((format!("run{}", p.dark), size))
                    .or_insert_with(|| {
                        RgbaImage::from_fn(size, size, |x, y| {
                            let radius = size as f32 / 2.;
                            let a = (radius + 0.5
                                - (x as f32 + 0.5 - radius).hypot(y as f32 + 0.5 - radius))
                            .clamp(0., 1.);
                            neutral(p.dark, (a * 230.) as u8)
                        })
                    });
                blit(
                    s,
                    dot,
                    (x - size as f32 / 2.).round() as i32,
                    (bottom - 12. * scale) as i32,
                    255,
                );
            }
        }
        if let Some(i) =
            hover.filter(|&i| p.names && i < items.len() && !items[i].divider() && drag.is_none())
        {
            let entry = &items[i];
            let key = format!("{}-{:.2}", entry.label, scale);
            if !self.labels.contains_key(&key) {
                if let Some(img) = surface::label(&entry.label, scale.max(0.85)) {
                    self.labels.insert(key.clone(), img);
                }
            }
            if let Some(label) = self.labels.get(&key) {
                let x = (mid + row[i].center - label.width() as f32 / 2.)
                    .clamp(0., (s.width() as i32 - label.width() as i32).max(0) as f32);
                blit(
                    s,
                    label,
                    x as i32,
                    (baseline - row[i].width - 12. * scale - label.height() as f32) as i32,
                    255,
                );
            }
        }
    }
}
#[test]
fn fallback_icons_are_derived_from_the_program_not_a_shared_bitmap() {
    let mut a = crate::profile::Entry::custom("X:\\Missing\\Alpha.exe");
    let mut b = a.clone();
    a.label = "Alpha".into();
    b.label = "Beta".into();
    assert_ne!(icon(&a), icon(&b));
}
