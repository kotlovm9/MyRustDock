use crate::tray_packet::Registration;

// Explorer uses the packed 32-bit wire layout even for x64 senders.
pub fn decode(bytes: &[u8]) -> Option<Registration> {
    let word = |offset: usize| {
        Some(u32::from_le_bytes(
            bytes.get(offset..offset + 4)?.try_into().ok()?,
        ))
    };
    if word(0)? != 0x34753423 {
        return None;
    }
    let operation = word(4)?;
    if !matches!(operation, 0 | 1 | 2 | 4) {
        return None;
    }
    let size = word(8)? as usize;
    if size < 24 || bytes.len() < 32 {
        return None;
    }
    let flags = word(20)?;
    let mut msg = Registration {
        operation,
        owner: word(12)?,
        uid: word(16)?,
        version: u32::MAX,
        ..Default::default()
    };
    if flags & 32 != 0 {
        if size < 952 {
            return None;
        }
        msg.guid.copy_from_slice(bytes.get(944..960)?);
    }
    if flags & 1 != 0 && operation <= 1 {
        msg.callback = word(24)?
    }
    if operation == 4 {
        if size < 804 {
            return None;
        }
        msg.version = word(808)?;
    }
    Some(msg)
}
