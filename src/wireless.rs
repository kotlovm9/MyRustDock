use serde_json::{json, Value};
use std::ptr::{null, null_mut};
use windows::{
    core::Result,
    Devices::{Bluetooth::*, Enumeration::*, Radios::*},
};
use windows_sys::Win32::NetworkManagement::WiFi::*;
type Row = (String, String, String);
pub fn request(kind: String, cmd: String, tx: std::sync::mpsc::Sender<Value>) {
    let done = tx.clone();
    let op = Radio::RequestAccessAsync().and_then(|op| {
        op.when(move |access| {
            if matches!(access, Ok(RadioAccessStatus::Allowed)) {
                spawn(kind, cmd, done)
            } else {
                let _ = done.send(json!({"denied":true}));
            }
        })
    });
    if op.is_err() {
        let _ = tx.send(json!({"denied":true}));
    }
}
pub fn spawn(kind: String, cmd: String, tx: std::sync::mpsc::Sender<Value>) {
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::*;
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let data = scan(&kind, &cmd, &tx).unwrap_or_else(|_| json!({"unavailable":true}));
        let _ = tx.send(data);
        if init.is_ok() {
            CoUninitialize()
        }
    });
}
fn scan(kind: &str, cmd: &str, progress: &std::sync::mpsc::Sender<Value>) -> Result<Value> {
    let wifi = kind == "wifi";
    let wanted = if wifi {
        RadioKind::WiFi
    } else {
        RadioKind::Bluetooth
    };
    let radios = Radio::GetRadiosAsync().and_then(|op| op.join());
    let mut on = false;
    let mut found = false;
    let mut denied = false;
    if let Ok(radios) = radios {
        for i in 0..radios.Size()? {
            let r = radios.GetAt(i)?;
            if r.Kind()? != wanted {
                continue;
            }
            found = true;
            if let Some(action) = cmd.strip_prefix("radio:") {
                let state = if action == "on" {
                    RadioState::On
                } else {
                    RadioState::Off
                };
                denied |= r.SetStateAsync(state)?.join()? != RadioAccessStatus::Allowed;
            }
            on |= r.State()? == RadioState::On;
        }
    } else if cmd.starts_with("radio:") {
        denied = true
    }
    let mut rows = vec![];
    let clients = if wifi { hotspot() } else { None };
    let mut problem = false;
    if on || !found {
        if wifi {
            if let Some((name, bars)) = connection() {
                let note =
                    bars.map_or_else(|| "Подключено".into(), |n| format!("Подключено · {n}/5"));
                rows.push((name, note, String::new()))
            }
        }
        if progress
            .send(json!({"enabled":found.then_some(on),"pending":true,"denied":denied,"rows":rows,"clients":clients}))
            .is_err()
        {
            return Ok(Value::Null);
        }
        problem = if wifi {
            networks(&mut rows, cmd).is_err()
        } else {
            bluetooth(&mut rows, cmd).is_err()
        };
    }
    if wifi {
        rows.sort_by_key(|r| !r.2.is_empty())
    }
    Ok(
        json!({"enabled":found.then_some(on),"denied":denied,"rows":rows,"problem":problem,"clients":clients}),
    )
}
fn bluetooth(rows: &mut Vec<Row>, cmd: &str) -> Result<()> {
    let mut success = false;
    for paired in [true, false] {
        for selector in [
            BluetoothDevice::GetDeviceSelectorFromPairingState(paired)?,
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(paired)?,
        ] {
            let Ok(list) = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
                &selector,
                None,
                DeviceInformationKind::AssociationEndpoint,
            )
            .and_then(|op| op.join()) else {
                continue;
            };
            success = true;
            for i in 0..list.Size()? {
                let d = list.GetAt(i)?;
                let name = d.Name()?.to_string();
                if name.is_empty() || rows.iter().any(|r| r.0 == name) {
                    continue;
                }
                let pairing = d.Pairing()?;
                let mut known = pairing.IsPaired()?;
                let mut action = String::new();
                if !known && pairing.CanPair()? {
                    action = format!("pair:{}", d.Id()?);
                    if cmd == action {
                        let status = pairing.PairAsync()?.join()?.Status()?;
                        known = matches!(
                            status,
                            DevicePairingResultStatus::Paired
                                | DevicePairingResultStatus::AlreadyPaired
                        );
                        if !known {
                            return Err(windows::core::Error::from(
                                windows::Win32::Foundation::E_FAIL,
                            ));
                        }
                    }
                }
                rows.push((
                    name,
                    if known {
                        "Сопряжено"
                    } else {
                        "Поблизости"
                    }
                    .into(),
                    if known { "quick".into() } else { action },
                ));
            }
        }
    }
    if success {
        Ok(())
    } else {
        Err(windows::core::Error::from(
            windows::Win32::Foundation::E_FAIL,
        ))
    }
}
fn networks(rows: &mut Vec<Row>, cmd: &str) -> std::result::Result<(), ()> {
    unsafe {
        let mut handle = null_mut();
        let mut version = 0;
        let mut adapters = null_mut();
        if WlanOpenHandle(2, null(), &mut version, &mut handle) != 0 {
            return Err(());
        }
        let mut ok = false;
        if WlanEnumInterfaces(handle, null(), &mut adapters) == 0 && !adapters.is_null() {
            for adapter in std::slice::from_raw_parts(
                (*adapters).InterfaceInfo.as_ptr(),
                (*adapters).dwNumberOfItems as usize,
            ) {
                let id = &adapter.InterfaceGuid;
                if adapter.isState == wlan_interface_state_connected
                    && !rows.iter().any(|r| r.2.is_empty())
                {
                    rows.push(("Wi-Fi".into(), "Подключено".into(), String::new()))
                }
                let mut list = null_mut();
                if WlanScan(handle, id, null(), null(), null()) == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(750));
                }
                if WlanGetAvailableNetworkList(handle, id, 0, null(), &mut list) != 0
                    || list.is_null()
                {
                    continue;
                }
                ok = true;
                for n in std::slice::from_raw_parts(
                    (*list).Network.as_ptr(),
                    (*list).dwNumberOfItems as usize,
                ) {
                    let name = String::from_utf8_lossy(
                        &n.dot11Ssid.ucSSID[..n.dot11Ssid.uSSIDLength.min(32) as usize],
                    )
                    .to_string();
                    if n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0 {
                        rows.retain(|r| r.0 != name && (r.0 != "Wi-Fi" || !r.2.is_empty()));
                    }
                    if name.is_empty() || rows.iter().any(|r| r.0 == name) {
                        continue;
                    }
                    let saved = n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
                    let connected = n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0;
                    let mut note = format!(
                        "{}% · {}",
                        n.wlanSignalQuality,
                        if connected {
                            "Подключено"
                        } else if saved {
                            "Сохранена"
                        } else {
                            "Доступна"
                        }
                    );
                    let action = if connected {
                        String::new()
                    } else if saved {
                        format!(
                            "join:{}",
                            String::from_utf16_lossy(
                                &n.strProfileName[..n
                                    .strProfileName
                                    .iter()
                                    .position(|&x| x == 0)
                                    .unwrap_or(256)]
                            )
                        )
                    } else {
                        "quick".into()
                    };
                    if saved && !connected && action == cmd {
                        let params = WLAN_CONNECTION_PARAMETERS {
                            wlanConnectionMode: wlan_connection_mode_profile,
                            strProfile: n.strProfileName.as_ptr(),
                            dot11BssType: n.dot11BssType,
                            ..Default::default()
                        };
                        note = if WlanConnect(handle, id, &params, null()) == 0 {
                            "Подключение…"
                        } else {
                            "Не удалось подключиться"
                        }
                        .into();
                    }
                    rows.push((name, note, action));
                }
                WlanFreeMemory(list.cast());
            }
            WlanFreeMemory(adapters.cast());
        }
        WlanCloseHandle(handle, null());
        if ok {
            Ok(())
        } else {
            Err(())
        }
    }
}

use windows::Networking::{
    Connectivity::{NetworkConnectivityLevel, NetworkInformation},
    NetworkOperators::{NetworkOperatorTetheringManager, TetheringOperationalState},
};
fn connection() -> Option<(String, Option<u8>)> {
    let list = NetworkInformation::GetConnectionProfiles().ok()?;
    for i in 0..list.Size().ok()? {
        let Ok(profile) = list.GetAt(i) else { continue };
        if !profile.IsWlanConnectionProfile().unwrap_or(false)
            || profile
                .GetNetworkConnectivityLevel()
                .unwrap_or(NetworkConnectivityLevel::None)
                == NetworkConnectivityLevel::None
        {
            continue;
        }
        let bars = profile.GetSignalBars().and_then(|b| b.Value()).ok();
        let name = profile
            .WlanConnectionProfileDetails()
            .and_then(|d| d.GetConnectedSsid())
            .or_else(|_| profile.ProfileName())
            .map(|v| v.to_string())
            .unwrap_or_default();
        return Some((
            if name.is_empty() {
                "Wi-Fi".into()
            } else {
                name
            },
            bars,
        ));
    }
    None
}
fn hotspot() -> Option<Vec<String>> {
    let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(
        &NetworkInformation::GetInternetConnectionProfile().ok()?,
    )
    .ok()?;
    if manager.TetheringOperationalState().ok()? != TetheringOperationalState::On {
        return None;
    }
    let list = manager.GetTetheringClients().ok()?;
    let mut clients = vec![];
    for i in 0..list.Size().ok()? {
        let c = list.GetAt(i).ok()?;
        let id = c
            .HostNames()
            .and_then(|h| h.GetAt(0))
            .and_then(|h| h.DisplayName())
            .or_else(|_| c.MacAddress())
            .ok()?;
        clients.push(id.to_string())
    }
    Some(clients)
}
#[derive(Default, Clone, Copy, PartialEq)]
pub struct Status {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub bars: Option<u8>,
    pub level: u8,
    pub mute: bool,
}
fn read_status() -> Status {
    let mut state = Status::default();
    if let Ok(a) = crate::controls::audio("") {
        state.level = a["level"].as_u64().unwrap_or(0) as u8;
        state.mute = a["mute"] == true;
    }
    if let Ok(radios) = Radio::GetRadiosAsync().and_then(|op| op.join()) {
        for i in 0..radios.Size().unwrap_or_default() {
            let Ok(r) = radios.GetAt(i) else { continue };
            let slot = match r.Kind() {
                Ok(RadioKind::WiFi) => &mut state.wifi,
                Ok(RadioKind::Bluetooth) => &mut state.bluetooth,
                _ => continue,
            };
            if let Ok(v) = r.State() {
                *slot = Some(*slot == Some(true) || v == RadioState::On)
            }
        }
    }
    if state.wifi != Some(false) {
        state.bars = connection().map(|(_, b)| b.unwrap_or(4))
    }
    state
}
#[derive(Default)]
pub struct Monitor {
    pub status: Status,
    rx: Option<std::sync::mpsc::Receiver<Status>>,
}
impl Monitor {
    pub fn poll(&mut self) -> bool {
        let rx = self.rx.get_or_insert_with(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            std::thread::spawn(move || unsafe {
                use windows::Win32::System::Com::*;
                let init = CoInitializeEx(None, COINIT_MULTITHREADED);
                while tx.send(read_status()).is_ok() {
                    std::thread::sleep(std::time::Duration::from_millis(650))
                }
                if init.is_ok() {
                    CoUninitialize()
                }
            });
            rx
        });
        let Ok(status) = rx.try_recv() else {
            return false;
        };
        let changed = self.status != status;
        self.status = status;
        changed
    }
}
