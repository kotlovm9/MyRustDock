// Fixed size data only, no text, balloon content, handles to graphics or pointers.
pub const TAG: usize = 0x51445432;
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Registration {
    pub operation: u32,
    pub owner: u32,
    pub uid: u32,
    pub callback: u32,
    pub version: u32,
    pub guid: [u8; 16],
}
