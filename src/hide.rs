pub fn advance(progress: &mut f32, hide: bool, dt: f32, duration_ms: u32) -> f32 {
    let step = dt * 1000. / duration_ms.max(1) as f32;
    *progress = (*progress + if hide { step } else { -step }).clamp(0., 1.);
    let t = *progress;
    t * t * t * (10. + t * (-15. + 6. * t))
}
pub fn near_edge(y: i32, work: i32, screen: i32) -> bool {
    (0..=5).contains(&(screen - y)) || (0..=5).contains(&(work - y))
}

#[derive(Default)]
pub struct FrameTimer(bool);
impl FrameTimer {
    pub fn active(&mut self, needed: bool) {
        use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
        if needed == self.0 {
            return;
        }
        if needed {
            self.0 = unsafe { timeBeginPeriod(1) } == 0;
        } else {
            unsafe {
                timeEndPeriod(1);
            }
            self.0 = false;
        }
    }
}
impl Drop for FrameTimer {
    fn drop(&mut self) {
        self.active(false);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smooth_start_reverse_and_finish() {
        let mut p = 0.;
        let first = advance(&mut p, true, 0.01, 250);
        assert!(first < 0.004);
        let halfway = advance(&mut p, true, 0.115, 250);
        assert!((halfway - 0.5).abs() < 0.001);
        let returning = advance(&mut p, false, 0.01, 250);
        assert!(returning < halfway && halfway - returning < 0.1);
        assert_eq!(advance(&mut p, false, 0.3, 250), 0.);
    }
    #[test]
    fn both_edges_wake_panel() {
        assert!(near_edge(1079, 1032, 1080));
        assert!(near_edge(1030, 1032, 1080));
        assert!(!near_edge(950, 1032, 1080));
    }
}
