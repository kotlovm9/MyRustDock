#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub fn place(
    screen: Placement,
    center: i32,
    bottom: i32,
    count: usize,
    scale: f32,
) -> Option<Placement> {
    if count == 0 || screen.w < 120 || bottom - screen.y < 90 {
        return None;
    }
    let w = (((count.min(4) * 212 + 12) as f32 * scale).round() as i32).min(screen.w - 12);
    let h = ((162. * scale).round() as i32).min(bottom - screen.y - 6);
    let x = (center - w / 2).clamp(screen.x + 6, screen.x + screen.w - w - 6);
    Some(Placement {
        x,
        y: bottom - h,
        w,
        h,
    })
}
pub fn fit((sw, sh): (i32, i32), (w, h): (i32, i32)) -> (i32, i32) {
    if sw <= 0 || sh <= 0 || w <= 0 || h <= 0 {
        return (0, 0);
    }
    let ratio = (w as f64 / sw as f64).min(h as f64 / sh as f64);
    (
        (sw as f64 * ratio).round() as i32,
        (sh as f64 * ratio).round() as i32,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_fits_on_both_edges() {
        let screen = Placement {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1040,
        };
        for cx in [-1910, -800, -8] {
            let r = place(screen, cx, 870, 3, 1.25).unwrap();
            assert!(r.x >= -1920 && r.x + r.w <= 0 && r.y + r.h == 870);
            assert!(r.w >= 600 && r.h > 120);
        }
    }
    #[test]
    fn preview_keeps_source_ratio() {
        assert_eq!(fit((1920, 1080), (200, 130)), (200, 113));
        assert_eq!(fit((1080, 1920), (200, 128)), (72, 128));
        assert_eq!(fit((0, 0), (200, 128)), (0, 0));
    }
    #[test]
    fn empty_group_has_no_popup() {
        assert!(place(
            Placement {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080
            },
            100,
            800,
            0,
            1.0
        )
        .is_none());
    }
}
