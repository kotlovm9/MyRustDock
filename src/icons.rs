use crate::profile::Entry;
use image::{
    imageops::{resize, FilterType},
    ImageFormat, RgbaImage,
};
use std::{fs, io, path::Path};

// All working surfaces use premultiplied BGRA for UpdateLayeredWindow.
pub(crate) fn premultiply(image: &mut RgbaImage) {
    for p in image.pixels_mut() {
        let a = p[3] as u16;
        for v in &mut p.0[..3] {
            *v = ((*v as u16 * a + 127) / 255) as u8;
        }
    }
}
// All decoded icons use the premultiplied BGRA format consumed by the layered window.
pub fn read(path: &Path) -> Option<RgbaImage> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::new(io::BufReader::new(file))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Ico)
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader.decode().ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    let longest = w.max(h);
    if longest < 16 || w.min(h) == 0 || img.pixels().all(|p| p[3] == 0) {
        return None;
    }
    for p in img.pixels_mut() {
        p.0.swap(0, 2);
    }
    premultiply(&mut img);
    let side = longest.min(512);
    if side != longest {
        let scale = |v: u32| ((v * side + longest / 2) / longest).max(1);
        img = resize(&img, scale(w), scale(h), FilterType::Lanczos3)
    }
    if w == h {
        return Some(img);
    }
    let mut square = RgbaImage::new(side, side);
    image::imageops::replace(
        &mut square,
        &img,
        ((side - img.width()) / 2).into(),
        ((side - img.height()) / 2).into(),
    );
    Some(square)
}

pub fn png(mut image: RgbaImage) -> io::Result<Vec<u8>> {
    for p in image.pixels_mut() {
        p.0.swap(0, 2);
        let a = p[3] as u32;
        for v in &mut p.0[..3] {
            *v = ((*v as u32 * 255 + a / 2)
                .checked_div(a)
                .unwrap_or_default()
                .min(255)) as u8
        }
    }
    let mut out = io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(io::Error::other)?;
    Ok(out.into_inner())
}

pub fn store(root: &Path, image: &RgbaImage) -> io::Result<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let bytes = png(image.clone())?;
    fs::create_dir_all(root)?;
    let mut hash = DefaultHasher::new();
    bytes.hash(&mut hash);
    let path = root.join(format!("{:016x}.png", hash.finish()));
    if !path.exists() {
        crate::profile::atomic_write(&path, &bytes)?;
    } else if fs::read(&path)? != bytes {
        return Err(io::Error::other(
            "Файл иконки повреждён. Выберите другую иконку.",
        ));
    }
    Ok(path.to_string_lossy().into_owned())
}

// The launcher's generic chrome_proxy icon is shared by all Chromium web apps.
// Select its own profile and app id, without reading browser history or account data.
pub fn web_app(local: &Path, entry: &Entry) -> Option<RgbaImage> {
    let arg = |k: &str| {
        entry
            .args
            .split_whitespace()
            .find_map(|s| s.strip_prefix(k))
    };
    let id = arg("--app-id=")?;
    if id.len() != 32 || !id.bytes().all(|c| (b'a'..=b'p').contains(&c)) {
        return None;
    }
    let profile = entry
        .args
        .split_once("--profile-directory=")
        .map(|(_, tail)| tail.split(" --").next().unwrap_or("").trim_matches('"'))
        .unwrap_or("Default");
    if profile.is_empty()
        || profile.len() > 64
        || !profile
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))
    {
        return None;
    }
    for browser in ["CentBrowser", "Google/Chrome", "Microsoft/Edge", "Vivaldi"] {
        let apps = local
            .join(browser)
            .join("User Data")
            .join(profile)
            .join("Web Applications");
        let dir = apps.join("Manifest Resources").join(id).join("Icons");
        if dir.is_dir() {
            for n in [512, 256, 192, 144, 128, 96, 64, 48, 32] {
                if let Some(img) = read(&dir.join(format!("{n}.png"))) {
                    return Some(img);
                }
            }
        }
        let crx = apps.join(format!("_crx_{id}"));
        if let Ok(files) = fs::read_dir(crx) {
            if let Some(img) = files
                .flatten()
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("ico")))
                .find_map(|p| read(&p))
            {
                return Some(img);
            }
        }
    }
    None
}

pub fn recent(root: &Path) -> Vec<(String, RgbaImage)> {
    let Ok(items) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut files = items
        .flatten()
        .filter_map(|file| {
            let p = file.path();
            if !file.file_type().ok()?.is_file() || p.extension()? != "png" {
                return None;
            }
            Some((file.metadata().ok()?.modified().ok()?, p))
        })
        .collect::<Vec<_>>();
    files.sort_unstable_by(|a, b| b.cmp(a));
    files
        .into_iter()
        .filter_map(|(_, p)| Some((p.to_string_lossy().into_owned(), read(&p)?)))
        .take(6)
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile;
    #[test]
    fn recent_icons_ignore_broken_files_and_limit_the_menu() {
        let root = std::env::temp_dir().join(format!("dock-recent-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for n in 0..9 {
            let img = RgbaImage::from_pixel(24, 24, image::Rgba([n * 10, 3, 7, 255]));
            store(&root, &img).unwrap();
        }
        std::fs::write(root.join("bad.png"), b"invalid").unwrap();
        assert_eq!(recent(&root).len(), 6);
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn imported_icon_survives_original_deletion_and_backup() {
        let root = std::env::temp_dir().join(format!("dock-icon-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("Значок.png");
        RgbaImage::from_pixel(112, 56, image::Rgba([232, 64, 16, 128]))
            .save(&source)
            .unwrap();
        let img = read(&source).unwrap();
        assert_eq!(img.dimensions(), (112, 112));
        assert_eq!(img.get_pixel(55, 0)[3], 0);
        assert_eq!(img.get_pixel(55, 27)[3], 0);
        assert_eq!(img.get_pixel(55, 28)[3], 128);
        assert_eq!(img.get_pixel(55, 55).0, [8, 32, 116, 128]);
        let path = store(&root, &img).unwrap();
        assert_eq!(path, store(&root, &img).unwrap());
        std::fs::remove_file(source).unwrap();
        assert_eq!(read(Path::new(&path)).unwrap(), img);
        let mut p = profile::Profile::default();
        let target = p.items[0].target.clone();
        p.items[0].icon_path = Some(path.clone());
        let bytes = crate::backup::pack(&p).unwrap();
        std::fs::remove_file(&path).unwrap();
        let (copy, images) = crate::backup::unpack(&bytes).unwrap();
        assert_eq!(copy.items[0].target, target);
        assert_eq!(images[0].0, 0);
        assert_eq!(image::load_from_memory(&images[0].1).unwrap().width(), 112);
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn web_apps_use_the_largest_valid_matching_icon() {
        let base = std::env::temp_dir().join(format!("dock-pwa-{}", std::process::id()));
        let e = profile::original().remove(0);
        let dir=base.join("CentBrowser/User Data/Default/Web Applications/Manifest Resources/fmgjjmmmlfnkbppncabfkddbjimcfncm/Icons");
        std::fs::create_dir_all(&dir).unwrap();
        for size in [48, 256] {
            RgbaImage::from_pixel(size, size, image::Rgba([10, 50, 100, 255]))
                .save(dir.join(format!("{size}.png")))
                .unwrap();
        }
        std::fs::write(dir.join("512.png"), b"broken").unwrap();
        assert_eq!(web_app(&base, &e).unwrap().width(), 256);
        let mut other = e.clone();
        other.args = "--profile-directory=.. --app-id=../../etc".into();
        assert!(web_app(&base, &other).is_none());
        std::fs::remove_dir_all(&base).unwrap();
    }
    #[test]
    fn multiframe_ico_and_jpeg_and_invalid_files() {
        let icon = read(Path::new("assets/logo.ico"))
            .or_else(|| read(Path::new("../assets/logo.ico")))
            .unwrap();
        assert!(icon.width() >= 128);
        let root = std::env::temp_dir().join(format!("dock-photo-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let photo = root.join("photo.jpg");
        image::RgbImage::from_pixel(80, 40, image::Rgb([230, 120, 0]))
            .save(&photo)
            .unwrap();
        let image = read(&photo).unwrap();
        assert_eq!(image.dimensions(), (80, 80));
        assert_eq!(image.get_pixel(1, 1)[3], 0);
        std::fs::write(&photo, b"invalid").unwrap();
        assert!(read(&photo).is_none());
        std::fs::remove_file(photo).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
