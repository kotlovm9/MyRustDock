use crate::tray_packet::Registration;
#[cfg(test)]
#[path = "tray_decode.rs"]
mod decoding;
#[cfg(test)]
use decoding::decode;

pub type Identity = (usize, u32, u128);
#[derive(Default, Debug, Clone, Copy)]
pub struct Route {
    pub owner: usize,
    pub uid: u32,
    pub pid: u32,
    pub callback: u32,
    pub version: Option<u32>,
}
#[derive(Default)]
pub struct Routes(std::collections::HashMap<Identity, Route>);
fn key((h, u, g): Identity) -> Identity {
    if g == 0 {
        (h, u, 0)
    } else {
        (0, 0, g)
    }
}
impl Routes {
    // Some shells report the GUID at add time but use HWND/uID for updates.
    // An ambiguous pair must never dispatch a click to a different icon.
    fn resolve(&self, id: Identity) -> Option<Identity> {
        let direct = key(id);
        if self.0.contains_key(&direct) {
            return Some(direct);
        }
        if id.2 != 0 || id.0 == 0 {
            return None;
        }
        let mut matches = self
            .0
            .iter()
            .filter(|(_, r)| r.owner == id.0 && r.uid == id.1);
        let (found, _) = matches.next()?;
        matches.next().is_none().then_some(*found)
    }
    pub fn record(&mut self, mut msg: Registration, pid: u32) {
        let h = msg.owner as i32 as isize as usize;
        msg.guid[0..4].reverse();
        msg.guid[4..6].reverse();
        msg.guid[6..8].reverse();
        let guid = u128::from_be_bytes(msg.guid);
        if guid == 0 && h == 0 {
            return;
        }
        let raw = (h, msg.uid, guid);
        let id = if msg.operation == 0 {
            key(raw)
        } else {
            self.resolve(raw).unwrap_or_else(|| key(raw))
        };
        if msg.operation != 0
            && h != 0
            && self
                .0
                .get(&id)
                .is_some_and(|r| r.owner != h || (pid != 0 && r.pid != pid))
        {
            return;
        }
        if msg.operation == 2 {
            self.0.remove(&id);
            return;
        }
        if !matches!(msg.operation, 0 | 1 | 4) {
            return;
        }
        if !self.0.contains_key(&id) && (msg.callback == 0 || self.0.len() >= 1024) {
            return;
        }
        let r = self.0.entry(id).or_default();
        if pid != 0 && h != 0 {
            if r.owner != h || r.pid != pid {
                *r = Route::default()
            }
            r.owner = h;
            r.pid = pid;
            // A GUID-only version update can omit the callback's original uID.
            if msg.operation == 0 || r.callback == 0 {
                r.uid = msg.uid;
            }
        }
        if msg.operation == 4 && msg.version <= 4 {
            r.version = Some(msg.version)
        }
        if (0x400..=0xffff).contains(&msg.callback) {
            r.callback = msg.callback
        }
    }
    pub fn candidate(&self, id: Identity) -> Option<Route> {
        self.0
            .get(&self.resolve(id)?)
            .copied()
            .filter(|r| r.callback >= 0x400 && r.pid != 0 && r.owner != 0)
    }
    pub fn lookup(&self, id: Identity, pid: u32) -> Option<Route> {
        self.candidate(id).filter(|r| r.pid == pid)
    }
    pub fn prune(&mut self, valid: impl Fn(&Route) -> bool) {
        self.0.retain(|_, r| valid(r))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuStyle {
    Original,
    Classic,
    Context,
    ModernMouse,
    Left,
    Incy,
}
impl MenuStyle {
    pub fn choose(name: &str, tooltip: &str, mode: u8) -> Self {
        match mode {
            1 => Self::Classic,
            2 => Self::Context,
            3 => Self::ModernMouse,
            4 => Self::Original,
            5 => Self::Left,
            _ if [name, tooltip].iter().any(|label| {
                label
                    .trim()
                    .split(|c: char| !c.is_alphanumeric())
                    .next()
                    .is_some_and(|word| word.eq_ignore_ascii_case("incy"))
            }) =>
            {
                Self::Incy
            }
            _ => Self::Original,
        }
    }
    pub fn events(self, uid: u32, version: Option<u32>, x: i32, y: i32) -> Vec<(usize, isize)> {
        let point = x as u16 as usize | ((y as u16 as usize) << 16);
        let event = |code: u32, v4: bool| {
            if v4 {
                (point, (code | ((uid & 0xffff) << 16)) as isize)
            } else {
                (uid as usize, code as isize)
            }
        };
        let right_click = |v4| vec![event(0x204, v4), event(0x205, v4)];
        let modern = version == Some(4);
        match self {
            Self::Original => {
                let mut out = right_click(modern);
                if version.is_none_or(|v| v >= 3) {
                    out.push(event(0x7b, modern || version.is_none()))
                }
                out
            }
            // AWT delegates mouse listeners and native context menus to separate callbacks.
            Self::Incy if version == Some(3) => {
                vec![event(0x204, false), event(0x205, false), event(0x7b, false)]
            }
            Self::Incy if modern => vec![event(0x7b, true)],
            Self::Left => vec![event(0x201, modern), event(0x202, modern)],
            Self::Classic | Self::Incy => right_click(false),
            Self::ModernMouse => right_click(true),
            Self::Context => vec![event(0x7b, true)],
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn packet(op: u32, h: u32, uid: u32, flags: u32) -> Vec<u8> {
        let mut b = vec![0; 964];
        for (offset, n) in [
            (0, 0x34753423u32),
            (4, op),
            (8, 956),
            (12, h),
            (16, uid),
            (20, flags),
            (24, 0x432),
            (808, 4),
        ] {
            b[offset..offset + 4].copy_from_slice(&n.to_le_bytes())
        }
        b
    }
    #[test]
    fn rejects_short_or_unrelated() {
        let mut b = packet(0, 20, 7, 1);
        assert!(decode(&b[..22]).is_none());
        b[0] = 0;
        assert!(decode(&b).is_none());
        assert!(decode(&packet(3, 10, 7, 0)).is_none());
        assert!(decode(&packet(0, 10, 7, 32)[..932]).is_none());
    }
    #[test]
    fn truncated_registration_and_closed_owners_are_never_clickable() {
        for (op, flags, size) in [(0, 33, 951u32), (4, 1, 803)] {
            let mut b = packet(op, 10, 7, flags);
            b[8..12].copy_from_slice(&size.to_le_bytes());
            assert!(decode(&b).is_none());
        }
        let mut routes = Routes::default();
        for h in [0, 20, 30] {
            routes.record(decode(&packet(0, h, 7, 1)).unwrap(), h + 1);
        }
        assert!(routes.candidate((0, 7, 0)).is_none());
        assert!(routes.candidate((20, 7, 0)).is_some());
        routes.prune(|route| route.pid != 21);
        assert!(routes.candidate((20, 7, 0)).is_none());
        assert!(routes.lookup((30, 7, 0), 31).is_some());
    }
    #[test]
    fn keeps_identity_and_version_on_updates() {
        let mut routes = Routes::default();
        for raw in [
            packet(0, 20, 7, 1),
            packet(4, 20, 7, 0),
            packet(1, 20, 7, 2),
        ] {
            routes.record(decode(&raw).unwrap(), 123);
        }
        let route = routes.lookup((20, 7, 0), 123).unwrap();
        assert_eq!(route.callback, 0x432);
        assert_eq!(route.version, Some(4));
        assert!(routes.lookup((20, 7, 0), 987).is_none());
        assert!(routes.lookup((20, 8, 0), 123).is_none());
        routes.record(decode(&packet(2, 20, 7, 0)).unwrap(), 123);
        assert!(routes.lookup((20, 7, 0), 123).is_none())
    }
    #[test]
    fn guid_is_independent_of_hwnd() {
        let mut routes = Routes::default();
        let mut b = packet(0, 40, 0, 33);
        b[944..960].copy_from_slice(&[
            0x78, 0x56, 0x34, 0x12, 2, 1, 4, 3, 5, 6, 7, 8, 9, 10, 11, 12,
        ]);
        routes.record(decode(&b).unwrap(), 300);
        let guid = 0x12345678_0102_0304_0506_0708090a0b0c;
        assert_eq!(routes.lookup((0, 0, guid), 300).unwrap().owner, 40);
        assert!(routes.lookup((0, 0, guid + 1), 300).is_none());
        b[4] = 2;
        b[12] = 0;
        routes.record(decode(&b).unwrap(), 0);
        assert!(routes.lookup((0, 0, guid), 300).is_none())
    }
    #[test]
    fn version_update_by_guid_keeps_original_callback_id() {
        let mut routes = Routes::default();
        let mut raw = packet(0, 40, 9, 33);
        raw[959] = 77;
        routes.record(decode(&raw).unwrap(), 300);
        raw[4] = 4;
        raw[16] = 0;
        routes.record(decode(&raw).unwrap(), 300);
        let route = routes.lookup((0, 0, 77), 300).unwrap();
        assert_eq!(route.version, Some(4));
        assert_eq!(route.uid, 9);
        raw[4] = 0;
        raw[16] = 5;
        routes.record(decode(&raw).unwrap(), 301);
        assert!(routes.lookup((0, 0, 77), 300).is_none());
        let next = routes.lookup((0, 0, 77), 301).unwrap();
        assert_eq!(next.uid, 5);
        assert_eq!(next.version, None);
        // A delayed delete from the previous window cannot remove its replacement.
        raw[4] = 2;
        raw[12] = 22;
        routes.record(decode(&raw).unwrap(), 300);
        assert!(routes.lookup((0, 0, 77), 301).is_some());
    }
    #[test]
    fn guid_registration_with_hwnd_version_update_is_unambiguous() {
        let mut routes = Routes::default();
        let mut b = packet(0, 40, 9, 33);
        b[959] = 17;
        routes.record(decode(&b).unwrap(), 123);
        routes.record(decode(&packet(4, 40, 9, 0)).unwrap(), 123);
        assert_eq!(routes.lookup((0, 0, 17), 123).unwrap().version, Some(4));
        assert_eq!(routes.lookup((40, 9, 0), 123).unwrap().uid, 9);
        assert!(routes.lookup((40, 9, 0), 900).is_none());
        assert!(routes.lookup((41, 9, 0), 123).is_none());
        b[959] = 23;
        routes.record(decode(&b).unwrap(), 123);
        assert!(routes.lookup((40, 9, 0), 123).is_none());
        assert!(routes.lookup((0, 0, 17), 123).is_some());
        assert!(routes.lookup((0, 0, 23), 123).is_some());
    }
    #[test]
    fn incy_supports_awt_mouse_listeners_and_modern_context() {
        let auto = MenuStyle::choose("IncY.exe", "", 0);
        assert_eq!(auto.events(7, Some(4), -12, 80), vec![(0x50fff4, 0x7007b)]);
        assert_eq!(
            auto.events(7, Some(3), -12, 80),
            vec![(7, 0x204), (7, 0x205), (7, 0x7b)]
        );
        assert_eq!(
            MenuStyle::choose("incy", "", 5).events(1, Some(3), 4, 5),
            vec![(1, 0x201), (1, 0x202)]
        );
        assert_eq!(auto.events(7, None, 4, 4), vec![(7, 0x204), (7, 0x205)]);
        assert_eq!(MenuStyle::choose("client", "INCY · Connected", 0), auto);
        for mode in [0, 4] {
            assert_eq!(
                MenuStyle::choose("Quincy", "Quincy", mode),
                MenuStyle::Original
            );
        }
        assert_eq!(
            MenuStyle::choose("incy", "", 1).events(7, Some(4), 4, 4),
            vec![(7, 0x204), (7, 0x205)]
        );
        assert_eq!(
            MenuStyle::choose("client", "", 2).events(7, None, 4, 4),
            vec![(0x40004, 0x7007b)]
        );
        assert_eq!(
            MenuStyle::choose("client", "", 3).events(7, None, 4, 4),
            vec![(0x40004, 0x70204), (0x40004, 0x70205)]
        );
        assert_eq!(MenuStyle::choose("incy", "", 4), MenuStyle::Original);
    }
    #[test]
    fn menu_coordinates_and_id() {
        assert_eq!(
            MenuStyle::Original.events(7, Some(4), -12, 80),
            vec![
                (0x50fff4, 0x70204),
                (0x50fff4, 0x70205),
                (0x50fff4, 0x7007b)
            ]
        );
        assert_eq!(
            MenuStyle::Original.events(12, Some(0), 100, 12),
            vec![(12, 0x204), (12, 0x205)]
        );
        assert_eq!(
            MenuStyle::Original.events(12, Some(3), 4, 4).last(),
            Some(&(12, 0x7b))
        );
        assert_eq!(
            MenuStyle::Original.events(12, None, 4, 4).last(),
            Some(&(0x40004, 0xc007b))
        )
    }
}
