use crate::profile::Profile;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const LIMIT: usize = 32;
const MAX_BYTES: u64 = 256 * 1024;
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: u64,
    pub name: String,
    via: String,
    kind: String,
    level: String,
    detail: String,
    pub percent: Option<u8>,
    pub charging: bool,
    pub asleep: bool,
}
impl Device {
    pub fn model(&self) -> Value {
        json!({"id":token(self.id),"name":self.name,"via":self.via,"kind":self.kind,"level":self.level,"detail":self.detail,"percent":self.percent,"asleep":self.asleep,"charging":self.charging})
    }
}
pub fn token(id: u64) -> String {
    format!("dev-{id:016x}")
}
pub fn identify(s: &str) -> Option<u64> {
    let digits = s.strip_prefix("dev-")?;
    if digits.len() != 16
        || !digits
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    u64::from_str_radix(digits, 16).ok()
}
fn device(row: &Value) -> Option<Device> {
    let key = row["key"].as_str()?.trim();
    let text = |field: &str| {
        row[field]
            .as_str()
            .unwrap_or("")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect::<String>()
    };
    let name = text("name");
    let asleep = row["asleep"] == true;
    if name.is_empty() || key.is_empty() || (row["connected"] == false && !asleep) {
        return None;
    }
    // Persist a stable token rather than exposing hardware identifiers in the profile.
    let id = key.bytes().fold(0xcbf29ce484222325u64, |acc, b| {
        (acc ^ b as u64).wrapping_mul(1099511628211)
    });
    Some(Device {
        id,
        name,
        kind: text("kind"),
        via: text("via"),
        level: if row["level"].is_string() {
            text("level")
        } else {
            text("levelText")
        },
        detail: text("detail"),
        asleep,
        charging: row["charging"] == true,
        percent: row["percent"]
            .as_u64()
            .filter(|n| *n <= 100)
            .map(|n| n as u8),
    })
}
pub fn parse(input: &str) -> Option<Vec<Device>> {
    if input.len() > MAX_BYTES as usize {
        return None;
    }
    let data: Value = serde_json::from_str(input.trim_start_matches('\u{feff}')).ok()?;
    let data = if data["version"] == 1 {
        &data["devices"]
    } else {
        &data
    };
    let mut seen = std::collections::BTreeSet::new();
    Some(
        data.as_array()?
            .iter()
            .filter_map(device)
            .filter(|d| seen.insert(d.id))
            .take(LIMIT)
            .collect(),
    )
}
pub fn move_widget(p: &mut Profile, id: u64, target: &str, after: bool) -> bool {
    let key = token(id);
    if key == target || !p.order.iter().any(|k| k == target) {
        return false;
    }
    let Some(from) = p.order.iter().position(|k| k == &key) else {
        return false;
    };
    p.order.remove(from);
    let to = p.order.iter().position(|k| k == target).unwrap() + usize::from(after);
    p.order.insert(to, key);
    to != from
}

#[derive(Default)]
pub struct Monitor {
    pub items: Vec<Device>,
    pending: Option<Receiver<Sample>>,
    next: Option<Instant>,
    pub message: &'static str,
}
struct Sample {
    data: Option<Vec<Device>>,
    message: &'static str,
    interval: u64,
}
impl Monitor {
    pub fn lookup(&self, name: &str) -> Option<&Device> {
        let id = identify(name)?;
        self.items.iter().find(|d| d.id == id)
    }
    pub fn visible(&self, p: &Profile) -> Vec<u64> {
        self.items
            .iter()
            .filter(|d| p.device_monitor && !p.hidden_devices.contains(&d.id))
            .map(|d| d.id)
            .collect()
    }
    pub fn arrange(&self, p: &mut Profile) {
        let mut slot = p
            .order
            .iter()
            .position(|k| k == "tray")
            .map_or(p.order.len(), |i| i + 1);
        while slot < p.order.len() && identify(&p.order[slot]).is_some() {
            slot += 1;
        }
        for d in &self.items {
            let k = token(d.id);
            if !p.order.contains(&k) && p.order.len() < crate::profile::TOOLS.len() + 128 {
                p.order.insert(slot, k);
                slot += 1;
            }
        }
    }
    pub fn request(&mut self) {
        self.next = None;
    }
    pub fn poll(&mut self, now: Instant, enabled: bool) -> bool {
        if !enabled {
            self.pending = None;
            self.next = None;
            let dirty = !self.items.is_empty() || !self.message.is_empty();
            self.items.clear();
            self.message = "";
            return dirty;
        }
        if let Some(rx) = &self.pending {
            let sample = match rx.try_recv() {
                Ok(s) => s,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => Sample {
                    data: None,
                    message: "Не удалось опросить BatteryHub",
                    interval: 30,
                },
            };
            self.pending = None;
            self.next = Some(now + Duration::from_secs(sample.interval));
            let items = sample.data.unwrap_or_default();
            let changed = self.items != items || self.message != sample.message;
            self.items = items;
            self.message = sample.message;
            return changed;
        }
        if self.next.is_none_or(|t| now >= t) {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(sample());
            });
        }
        false
    }
}
fn status_file() -> Option<Vec<Device>> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("WirelessBattery/status.json");
    let meta = path.metadata().ok()?;
    if meta.len() > MAX_BYTES || meta.modified().ok()?.elapsed().ok()? > Duration::from_secs(120) {
        return None;
    }
    parse(&std::fs::read_to_string(path).ok()?)
}

fn executable(root: &std::path::Path) -> Option<PathBuf> {
    let path = root.join("BatteryHub/BatteryHub.exe");
    path.is_file().then_some(path)
}
fn sample() -> Sample {
    // Don't query the same receivers twice when a separate monitor is actively reporting.
    if let Some(items) = status_file().filter(|v| !v.is_empty()) {
        return Sample {
            data: Some(items),
            message: "BatteryHub · фоновый монитор",
            interval: 5,
        };
    }
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| executable(exe.parent()?));
    let portable = bundled.is_some();
    let Some(path) =
        bundled.or_else(|| executable(std::path::Path::new(&std::env::var_os("ProgramFiles")?)))
    else {
        return Sample {
            data: None,
            message: "Нет папки BatteryHub. Распакуйте весь архив MyRustDock и повторите опрос.",
            interval: 15,
        };
    };
    let data = read_cli(path);
    let message = match &data {
        Some(devices) if devices.is_empty() && portable => {
            "BatteryHub Portable · устройств не найдено. Разбудите устройство и нажмите «Обновить»."
        }
        Some(devices) if devices.is_empty() => "BatteryHub не обнаружил подключённых устройств.",
        Some(_) if portable => "BatteryHub Portable · опрос каждые 30 с",
        Some(_) => "BatteryHub · опрос каждые 30 с",
        None if portable => {
            "BatteryHub Portable не ответил. Проверьте папку BatteryHub и повторите опрос."
        }
        None => "Нет ответа BatteryHub. Повторите опрос.",
    };
    Sample {
        data,
        message,
        interval: 30,
    }
}
#[cfg(windows)]
fn read_cli(path: PathBuf) -> Option<Vec<Device>> {
    use std::{
        io::Read,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut child = Command::new(&path)
        .current_dir(path.parent()?)
        .arg("--json")
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        if out.take(MAX_BYTES + 1).read_to_string(&mut text).is_ok() {
            let _ = tx.send(text);
        }
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if start.elapsed() < Duration::from_secs(15) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    parse(&rx.recv_timeout(Duration::from_secs(1)).ok()?)
}
#[cfg(not(windows))]
fn read_cli(_: PathBuf) -> Option<Vec<Device>> {
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batteryhub_separates_equal_names_and_keeps_keys_when_reordered() {
        let a = r#"{"key":"mouse:1","name":"Dual","kind":"mouse","via":"USB","connected":true,"percent":100,"charging":true}"#;
        let b = r#"{"key":"mouse:2","name":"Dual","kind":"mouse","percent":0,"connected":true}"#;
        let list = parse(&format!("[{a},{b},{b}]")).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].percent, Some(100));
        assert_eq!(list[1].percent, Some(0));
        assert_ne!(list[0].id, list[1].id);
        assert_eq!(list[0], parse(&format!("[{b},{a}]")).unwrap()[1]);
        let mut profile = Profile::default();
        let m = Monitor {
            items: list.clone(),
            ..Default::default()
        };
        m.arrange(&mut profile);
        let id = list[0].id;
        let other = list[1].id;
        assert_eq!(m.lookup(&token(id)).unwrap().name, "Dual");
        assert!(move_widget(&mut profile, id, "clock", false));
        assert!(
            profile.order.iter().position(|v| v == &token(id))
                < profile.order.iter().position(|v| v == "clock")
        );
        profile.hidden_devices.insert(other);
        let restored = Profile::parse(&profile.serialize());
        assert_eq!(profile.order, restored.order);
        assert_eq!(m.visible(&restored), vec![id]);
        assert!(!move_widget(&mut profile, id, "unknown", false));
    }
    #[test]
    fn unavailable_is_not_zero() {
        let list=parse(r#"[{"key":"x","name":"A","percent":-1,"level":"High"},{"key":"y","name":"B","percent":101,"asleep":true},{"key":"z","name":"C","percent":50,"connected":false},{},{"key":null}]"#).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].percent, None);
        assert_eq!(list[1].percent, None);
        assert!(list[1].asleep);
        assert!(parse("{}").is_none());
        assert!(parse("[").is_none());
        assert!(parse("[]").unwrap().is_empty());
    }
    #[test]
    fn malformed_tokens_cannot_change_buttons() {
        let p =
            Profile::parse("order=dev-1,dev-bad,dev-002f000000000001,clock,dev-002f000000000001\n");
        assert_eq!(p.order.len(), crate::profile::TOOLS.len() + 1);
    }
}
#[cfg(windows)]
#[test]
#[ignore = "Requires the portable distribution next to this test executable"]
fn bundled_monitor_reads_devices_without_an_installation() {
    let result = sample();
    assert!(result.data.is_some(), "{}", result.message);
    assert!(result.message.contains("Portable"), "{}", result.message);
}
#[test]
fn live_and_background_batteryhub_agree_on_the_same_widget() {
    let live = parse(r#"[{"name":"Keyboard","key":"kb:12","level":"High","percent":67}]"#).unwrap();
    let background=parse(r#"{"version":1,"devices":[{"name":"Keyboard","key":"kb:12","levelText":"High","percent":67,"live":true,"connected":true}]}"#).unwrap();
    assert_eq!(live, background);
    assert!(parse(r#"{"version":2,"devices":[]}"#).is_none());
}
