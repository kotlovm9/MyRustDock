use crate::profile::{atomic_write, Profile};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{fs, io, path::Path};
const LIMIT: u64 = 64 * 1024 * 1024;
fn invalid() -> io::Error {
    io::Error::other("Неполный, повреждённый или слишком большой архив QuayDock")
}
fn read(path: &Path) -> io::Result<Vec<u8>> {
    if fs::metadata(path)?.len() > LIMIT {
        return Err(invalid());
    }
    fs::read(path)
}
pub fn pack(p: &Profile) -> io::Result<Vec<u8>> {
    let mut icons = vec![];
    let mut total = 0;
    for (i, item) in p.items.iter().enumerate() {
        if let Some(path) = &item.icon_path {
            let bytes = read(Path::new(path))?;
            total += bytes.len() as u64;
            if total > LIMIT * 3 / 4 {
                return Err(invalid());
            }
            icons.push(json!([i, STANDARD.encode(bytes)]));
        }
    }
    let out = serde_json::to_vec(&json!({"version":1,"profile":p.serialize(),"icons":icons}))?;
    if out.len() as u64 > LIMIT {
        return Err(invalid());
    }
    Ok(out)
}
fn without_fields(ini: &str, fields: &[&str]) -> String {
    ini.split_inclusive('\n')
        .filter(|line| !fields.iter().any(|key| line.starts_with(key)))
        .collect()
}
// RC1 added a fixed block before notify_position. Discard only its validated fields.
fn matches_rc1(ini: &str, old: &str) -> bool {
    let Some((before, after)) = old.split_once("notify_position=") else {
        return false;
    };
    let Some(block) = ini
        .strip_prefix(before)
        .and_then(|s| s.strip_suffix(after))
        .and_then(|s| s.strip_suffix("notify_position="))
    else {
        return false;
    };
    let mut lines = block.lines();
    for (key, max) in [
        ("hg_frost", 100),
        ("hg_tint", 100),
        ("hg_refraction", 100),
        ("hg_saturation", 100),
        ("hg_surface", 100),
        ("hyperglass", 1),
        ("hg_flat_maximized", 1),
    ] {
        let Some((name, v)) = lines.next().and_then(|l| l.split_once('=')) else {
            return false;
        };
        if name != key
            || !v
                .parse::<u8>()
                .is_ok_and(|n| n <= max && n.to_string() == v)
        {
            return false;
        }
    }
    lines.next().is_none() && block.ends_with('\n')
}
type Icons = Vec<(usize, Vec<u8>)>;
pub fn unpack(bytes: &[u8]) -> io::Result<(Profile, Icons)> {
    let model: Value = serde_json::from_slice(bytes)?;
    let ini = model["profile"].as_str().ok_or_else(invalid)?;
    if model["version"] != 1
        || ini.len() > 2_000_000
        || ini.lines().count() > 5000
        || ini.contains('\0')
    {
        return Err(invalid());
    }
    let p = Profile::parse(ini);
    let normalized = p.serialize();
    // Older backups must still be a canonical serialization for their release.
    if normalized != ini {
        let v091 = without_fields(&normalized, &["bar_length=", "bar_radius="]);
        let v083 = without_fields(&v091, &["device_monitor=", "hide_device="]);
        let v082 = without_fields(
            &v083,
            &["bar_dark=", "tray_columns=", "tray_size=", "tray_gap="],
        );
        if v091 != ini
            && !matches_rc1(ini, &v091)
            && v083 != ini
            && v082 != ini
            && without_fields(&v082, &["reveal_delay=", "show_media=", "order="]) != ini
        {
            return Err(invalid());
        }
    }
    let mut icons = Vec::new();
    let mut expected = p
        .items
        .iter()
        .enumerate()
        .filter(|(_, e)| e.icon_path.is_some())
        .map(|(i, _)| i);
    for item in model["icons"].as_array().ok_or_else(invalid)? {
        let i = expected.next().ok_or_else(invalid)?;
        if item[0] != i {
            return Err(invalid());
        }
        let data = STANDARD
            .decode(item[1].as_str().ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        let mut reader =
            image::ImageReader::with_format(io::Cursor::new(&data), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let img = reader.decode().map_err(|_| invalid())?;
        if img.width() != img.height() || img.width() < 16 {
            return Err(invalid());
        }
        icons.push((i, data));
    }
    if expected.next().is_some() {
        return Err(invalid());
    }
    Ok((p, icons))
}
pub fn export(p: &Profile, path: &Path) -> io::Result<()> {
    let data = pack(p)?;
    unpack(&data)?;
    atomic_write(path, &data)
}
pub fn restore(old: &Profile, path: &Path) -> io::Result<Profile> {
    let (mut p, icons) = unpack(&read(path)?)?;
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = crate::profile::file().with_file_name(format!("restore-{time}"));
    fs::create_dir_all(&root)?;
    atomic_write(&root.join("before.ini"), old.serialize().as_bytes())?;
    for (i, data) in icons {
        let dest = root.join(format!("{i}.png"));
        atomic_write(&dest, &data)?;
        p.items[i].icon_path = Some(dest.to_string_lossy().into());
    }
    p.save()?;
    Ok(p)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_v070_with_large_tray_keys() {
        let old = include_str!("v070-test.ini").replace("\r\n", "\n");
        let data = serde_json::to_vec(&json!({"version":1,"profile":old,"icons":[]})).unwrap();
        let (p, _) = unpack(&data).unwrap();
        assert_eq!(p.tray, [42, 9007199254740995]);
        assert!(!p.battery_pct);
        assert_eq!(p.size, 58);
        assert_eq!(p.items.iter().filter(|e| e.divider()).count(), 2);
        assert_eq!(p.reveal_delay, 180);
    }
    #[test]
    fn accepts_v082_and_preserves_a_custom_tray_on_reexport() {
        let sample=include_str!("v070-test.ini").replace("\r\n","\n").replace("tray=42\n",
            "reveal_delay=270\nshow_media=1\norder=power,cpu,ram,vram,active_app,media,clock,tray,lang,wifi,sound,bluetooth,calc,battery,trash,notifications\ntray=42\n");
        let archive =
            serde_json::to_vec(&json!({"version":1,"profile":sample,"icons":[]})).unwrap();
        let (mut p, _) = unpack(&archive).unwrap();
        assert_eq!(p.reveal_delay, 270);
        p.hidden_order = vec![999, 1, 7];
        p.tray_size = 36;
        p.tray_columns = 8;
        let (new, _) = unpack(&pack(&p).unwrap()).unwrap();
        assert_eq!(new.hidden_order, p.hidden_order);
        assert_eq!(new.tray_grid(19), p.tray_grid(19));
    }
    #[test]
    fn backup_roundtrip() {
        let mut p = Profile {
            tray: vec![5, 7],
            battery_pct: false,
            ..Default::default()
        };
        p.add_divider(2);

        let bytes = pack(&p).unwrap();
        let (r, icons) = unpack(&bytes).unwrap();
        assert!(icons.is_empty());
        assert_eq!(p.serialize(), r.serialize());
        assert!(unpack(&bytes[..bytes.len() / 2]).is_err());
        assert!(unpack(br#"{"profile":"invalid","version":1,"icons":[]}"#).is_err());
    }
    #[test]
    fn png_survives_missing_source() {
        let path = std::env::temp_dir().join(format!("qd-{}.png", std::process::id()));
        let mut p = Profile::default();
        p.items[0].icon_path = Some(path.to_string_lossy().into());
        image::RgbaImage::new(24, 24).save(&path).unwrap();
        let bytes = pack(&p).unwrap();
        std::fs::remove_file(path).unwrap();
        let (_, icons) = unpack(&bytes).unwrap();
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].0, 0);
    }
}
#[test]
fn imports_091_and_first_preview_without_losing_tray_or_accepting_junk() {
    let p = Profile {
        tray: vec![5, 8],
        ..Default::default()
    };
    let old = without_fields(&p.serialize(), &["bar_length=", "bar_radius="]);
    let rc1=old.replacen("notify_position=", "hg_frost=40\nhg_tint=50\nhg_refraction=67\nhg_saturation=62\nhg_surface=0\nhyperglass=1\nhg_flat_maximized=0\nnotify_position=",1);
    let archive =
        |s: &str| serde_json::to_vec(&json!({"version":1,"profile":s,"icons":[]})).unwrap();
    for ini in [&old, &rc1] {
        let (restored, _) = unpack(&archive(ini)).unwrap();
        assert_eq!(restored.serialize(), p.serialize());
    }
    assert!(unpack(&archive(&rc1.replace("hg_surface=0", "hg_surface=999"))).is_err());
    assert!(unpack(&archive(&rc1.replace("hg_tint", "hg_unknown"))).is_err());
}
