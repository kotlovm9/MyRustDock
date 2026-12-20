use image::RgbaImage;
pub fn battery(img: &mut RgbaImage, x: i32, h: i32, n: u8, charging: bool, dark: bool) {
    let w = h * 20 / 28;
    let height = h * 10 / 28;
    let y = (h - height) / 2;
    let color = if n <= 15 && !charging {
        [72, 79, 250, 255]
    } else if n <= 25 && !charging {
        [64, 191, 255, 255]
    } else {
        [101, 212, 55, 255]
    };
    let fill = ((w - 4) * i32::from(n) + 50) / 100;
    for row in 0..height {
        for col in 0..w + 2 {
            let edge = col == 0 || col == w - 1 || row == 0 || row == height - 1;
            let outline = if col >= w {
                (row - height / 2).abs() < height / 3
            } else {
                edge && !((row == 0 || row == height - 1) && (col == 0 || col == w - 1))
            };
            let bolt = charging
                && row > 0
                && row < height - 1
                && (col - w / 2 + (row - height / 2) / 2).abs() <= 1;
            let pixel = if bolt {
                [255; 4]
            } else if outline {
                if dark {
                    [204, 209, 206, 255]
                } else {
                    [90, 83, 75, 255]
                }
            } else if row >= 2 && row < height - 2 && col >= 2 && col < 2 + fill {
                color
            } else {
                continue;
            };
            if let Some(dest) = img.get_pixel_mut_checked((x + 3 + col) as u32, (y + row) as u32) {
                dest.0 = pixel
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_battery_outline_contrasts_with_both_panel_themes() {
        for dark in [true, false] {
            let mut img = RgbaImage::new(28, 28);
            battery(&mut img, 0, 28, 0, false, dark);
            let visible: Vec<_> = img.pixels().filter(|p| p[3] > 0).collect();
            assert!(!visible.is_empty());
            assert!(visible.iter().all(|p| (p[1] > 128) == dark));
        }
    }
    #[test]
    fn charge_changes_fill_and_charging_mark() {
        for h in [22, 28, 35, 42, 52, 84] {
            let render = |n, c| {
                let mut img = RgbaImage::new(h as u32, h as u32);
                battery(&mut img, 0, h, n, c, true);
                img
            };
            let mut prior = 0;
            for n in 0..=100 {
                let pic = render(n, false);
                let pixels = pic.pixels().filter(|v| v[3] > 0).count();
                assert!(pixels >= prior);
                prior = pixels;
            }
            assert_ne!(render(0, false), render(100, false));
            assert_ne!(render(100, true), render(100, false));
            assert!(render(10, false).pixels().any(|p| p[2] > 230 && p[1] < 100));
            assert!(render(100, false)
                .pixels()
                .any(|p| p[1] > 200 && p[2] < 100));
        }
    }
}
