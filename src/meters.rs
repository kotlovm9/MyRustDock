use std::ptr::{null, null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::FILETIME,
        System::{Performance::*, Power::*, SystemInformation::*, Threading::GetSystemTimes},
    },
};
pub fn load(old: (u64, u64), new: (u64, u64)) -> Option<u64> {
    let total = new.1.checked_sub(old.1)?;
    let idle = new.0.checked_sub(old.0)?;
    (total.saturating_sub(idle) * 100).checked_div(total)
}
fn sample() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) + u64::from(t.dwLowDateTime);
    (unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0)
        .then(|| (ticks(idle), ticks(kernel) + ticks(user)))
}
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Gpu {
    fn new() -> Option<Self> {
        unsafe {
            let mut query = null_mut();
            if PdhOpenQueryW(null(), 0, &mut query) != 0 {
                return None;
            }
            let mut gpu = Self {
                query,
                counter: null_mut(),
            };
            if PdhAddEnglishCounterW(
                query,
                w!("\\GPU Adapter Memory(*)\\Dedicated Usage"),
                0,
                &mut gpu.counter,
            ) != 0
            {
                return None;
            }
            Some(gpu)
        }
    }
    fn bytes(&self) -> Option<i64> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut bytes, mut n) = (0, 0);
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_LARGE,
                &mut bytes,
                &mut n,
                null_mut(),
            );
            if bytes == 0 || bytes > 1048576 {
                return None;
            }
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            let ptr = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_LARGE, &mut bytes, &mut n, ptr)
                != 0
                || n as usize * std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() > bytes as usize
            {
                return None;
            }
            std::slice::from_raw_parts(ptr, n as usize)
                .iter()
                .filter(|i| i.FmtValue.CStatus <= 1)
                .map(|i| i.FmtValue.Anonymous.largeValue)
                .max()
        }
    }
}
#[derive(Default)]
pub struct Meters {
    previous: Option<(u64, u64)>,
    gpu: Option<Option<Gpu>>,
}
impl Meters {
    pub fn cpu(&mut self) -> String {
        let now = sample();
        let pct = self.previous.zip(now).and_then(|(old, new)| load(old, new));
        self.previous = now;
        pct.map_or("—".into(), |n| format!("{n}%"))
    }
    pub fn gpu(&mut self) -> String {
        self.gpu
            .get_or_insert_with(Gpu::new)
            .as_ref()
            .and_then(Gpu::bytes)
            .map_or("—".into(), |v| format!("{:.1}G", v as f64 / 1073741824.))
    }
}
pub fn ram() -> String {
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return "—".into();
    }
    format!("{}%", m.dwMemoryLoad)
}
pub fn battery() -> Option<(u8, bool)> {
    let mut b = SYSTEM_POWER_STATUS::default();
    (unsafe { GetSystemPowerStatus(&mut b) } != 0
        && b.BatteryFlag & 128 == 0
        && b.BatteryLifePercent <= 100)
        .then_some((b.BatteryLifePercent, b.BatteryFlag & 8 != 0))
}
