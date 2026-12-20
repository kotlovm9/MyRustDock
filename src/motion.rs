use crate::profile::Profile;

#[derive(Default, Clone, Copy, Debug)]
pub struct Tile {
    pub center: f32,
    pub width: f32,
}

pub fn scale_for(p: &Profile, count: usize, width: i32, dpi: f32) -> f32 {
    let required = count as f32 * (p.size + p.gap) as f32 + 3.0 * (p.max - p.size) as f32 + 68.0;
    dpi.min((width - 16).max(1) as f32 / required)
}

pub fn targets(p: &Profile, dividers: &[bool], scale: f32, mouse: Option<f32>) -> Vec<f32> {
    let base = p.size as f32 * scale;
    let gap = p.gap as f32 * scale;
    let step = base + gap;
    let widths: Vec<_> = dividers
        .iter()
        .map(|&d| if d { base * 0.32 } else { base })
        .collect();
    let Some(mx) = mouse else { return widths };
    let centers = position(&widths, gap);
    // Sample the lens against the resting positions to avoid feedback as icons expand.
    centers
        .iter()
        .zip(dividers)
        .map(|(tile, &separator)| {
            if separator {
                return tile.width;
            }
            let distance = ((mx - tile.center).abs() / (step * 2.35)).min(1.0);
            let weight = (distance * std::f32::consts::PI).cos() * 0.5 + 0.5;
            base + weight * (p.max - p.size) as f32 * scale
        })
        .collect()
}

pub fn position(widths: &[f32], gap: f32) -> Vec<Tile> {
    let mut x = -(widths.iter().sum::<f32>() + widths.len().saturating_sub(1) as f32 * gap) * 0.5;
    widths
        .iter()
        .map(|&width| {
            let center = x + width * 0.5;
            x += width + gap;
            Tile { center, width }
        })
        .collect()
}

pub fn approach(current: &mut f32, target: f32, dt: f32, rate: f32) -> bool {
    let delta = target - *current;
    if delta.abs() < 0.06 {
        *current = target;
        return false;
    }
    *current += delta * (1.0 - (-rate * dt).exp());
    true
}

pub fn hit(tiles: &[Tile], x: f32, gap: f32) -> Option<usize> {
    tiles
        .iter()
        .position(|t| (x - t.center).abs() <= (t.width + gap) * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_elapsed_time_preserves_icon_size() {
        let mut width = 70.;
        approach(&mut width, 100., 0., 31.);
        assert_eq!(width, 70.);
    }
    #[test]
    fn symmetric_lens() {
        let p = Profile::default();
        let w = targets(&p, &[false; 5], 1., Some(0.));
        assert_eq!(w[2], 100.);
        assert_eq!(w[0], w[4]);
        let row = position(&w, 1.);
        assert!(row[2].center.abs() < 0.01);
        assert_eq!(hit(&row, 0., 1.), Some(2));
    }
    #[test]
    fn screen_fit() {
        let p = Profile::default();
        for width in [1024, 1366, 1920, 2560, 3840] {
            let s = scale_for(&p, 18, width, 1.5);
            let w = targets(&p, &[false; 18], s, Some(12.));
            assert!(w.iter().sum::<f32>() + 17. * s + 46. * s < width as f32);
        }
    }
    #[test]
    fn divider_stays_fixed() {
        let p = Profile::default();
        let w = targets(&p, &[false, true, false], 1., Some(0.));
        assert!((w[1] - 22.4).abs() < 0.01);
    }
    #[test]
    fn stable_at_multiple_frame_rates() {
        let mut a = 70.;
        let mut b = 70.;
        for _ in 0..6 {
            approach(&mut a, 100., 1. / 60., 25.);
        }
        for _ in 0..16 {
            approach(&mut b, 100., 1. / 160., 25.);
        }
        assert!((a - b).abs() < 0.01);
    }
}
