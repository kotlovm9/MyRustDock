#[path = "../src/backup.rs"]
pub mod backup;
#[path = "../src/battery.rs"]
pub mod battery;
#[path="../src/devices.rs"]
pub mod devices;
#[path = "../src/behavior.rs"]
pub mod behavior;
#[path = "../src/layout.rs"]
pub mod layout;
#[path = "../src/profile.rs"]
pub mod profile;

#[path = "../src/tray_packet.rs"]
pub mod tray_packet;
#[path = "../src/tray_protocol.rs"]
pub mod tray_protocol;

#[cfg(test)]
mod installation {
    use crate::{
        backup,
        profile::{self, Profile},
    };
    use std::{env, fs, process::Command};

    #[test]
    fn backup_restores_grid_menu_choice_and_theme_on_disk() {
        // Only give the child its own empty data directory. No process-wide env mutation.
        const KEY: &str = "QUAY_TEST_SANDBOX";
        if let Some(dir) = env::var_os(KEY) {
            let root = std::path::PathBuf::from(dir);
            assert_eq!(profile::file(), root.join("QuayDock/dock-v3.ini"));
            assert!(root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("quay-check-"));
            assert!(!root.join("QuayDock").exists());
            let previous = Profile::default();
            let current = Profile::parse("bar_dark=0\ntray_size=38\ntray_columns=8\ntray_gap=4\ntray_menu=18446744073709551615,2\nhidden_icon=17\nhidden_icon=3");
            let path = root.join("копия настроек.quay");
            previous.save().unwrap();
            backup::export(&current, &path).unwrap();
            backup::restore(&previous, &path).unwrap();
            let restored = Profile::load();
            assert_eq!(restored.serialize(), current.serialize());
            assert_eq!(restored.hidden_ids([3, 5, 17]), [17, 3, 5]);
            assert_eq!(restored.menu_modes.get(&u64::MAX), Some(&2));
            assert_eq!(restored.bar_rgb(), [241, 243, 247]);
            assert_eq!(previous.bar_rgb(), [36, 41, 46]);
            let prior = fs::read_dir(root.join("QuayDock"))
                .unwrap()
                .filter_map(|d| fs::read_to_string(d.unwrap().path().join("before.ini")).ok())
                .collect::<Vec<_>>();
            assert_eq!(prior, [previous.serialize()]);
            fs::write(&path, b"broken").unwrap();
            assert!(backup::restore(&restored, &path).is_err());
            assert_eq!(Profile::load().serialize(), current.serialize());
            return;
        }
        let root = env::temp_dir().join(format!(
            "quay-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "installation::backup_restores_grid_menu_choice_and_theme_on_disk",
            ])
            .env(KEY, &root)
            .env("LOCALAPPDATA", &root)
            .output()
            .unwrap();
        let saved = root.join("QuayDock/dock-v3.ini").is_file();
        fs::remove_dir_all(&root).unwrap();
        assert!(
            saved && child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}
#[path="../src/tasks.rs"]
pub mod tasks;
#[path="../src/icons.rs"]
pub mod icons;
