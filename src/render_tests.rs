use crate::{
    motion::{position, targets},
    profile::{Entry, Profile},
    skin::{Frame, Skin},
};
use image::RgbaImage;
use std::collections::BTreeMap;

#[test]
fn native_render_has_a_clear_margin_and_draws_hover_label() {
    let p = Profile::default();
    let mut skin = Skin::new();
    let mut pixels = RgbaImage::new(1500, 205);
    let separators: Vec<_> = p.items.iter().map(Entry::divider).collect();
    let mut groups = BTreeMap::new();
    groups.insert("code".into(), vec![]);
    let rest = position(&targets(&p, &separators, 1., None), 1.);
    for hover in [None, Some(9usize)] {
        let cursor = hover.map(|i| rest[i].center);
        let row = position(&targets(&p, &separators, 1., cursor), 1.);
        skin.draw(
            &mut pixels,
            Frame {
                p: &p,
                items: &p.items,
                row: &row,
                groups: &groups,
                scale: 1.,
                hover,
                pressed: None,
                jump: None,
                drag: None,
            },
        );
        assert!(pixels
            .rows()
            .all(|mut r| r.next().unwrap()[3] == 0 && r.next_back().unwrap()[3] == 0));
        assert!(pixels.pixels().filter(|p| p[3] > 100).count() > 60_000);
        let top = pixels
            .rows()
            .position(|mut row| row.any(|p| p[3] > 100))
            .unwrap();
        if hover.is_some() {
            assert!(top < 65)
        } else {
            assert!(top > 95)
        }
        if let Ok(folder) = std::env::var("QUAYDOCK_RENDER_DIR") {
            let mut rgb = pixels.clone();
            for p in rgb.pixels_mut() {
                p.0.swap(0, 2);
                let alpha = u32::from(p[3]);
                for v in &mut p.0[..3] {
                    *v = (u32::from(*v) * 255 + alpha / 2)
                        .checked_div(alpha)
                        .unwrap_or(0)
                        .min(255) as u8;
                }
            }
            let name = if hover.is_some() {
                "hover.png"
            } else {
                "rest.png"
            };
            rgb.save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    }
}
