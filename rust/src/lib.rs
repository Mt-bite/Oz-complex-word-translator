pub mod card;
pub mod character;
pub mod dictionary;
pub mod input;
pub mod menu;
pub mod mobs;
pub mod render3d;
pub mod selection;
pub mod settings;
pub mod single_instance;
pub mod text_dwrite;

pub fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) struct ComGuard(pub(crate) bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[inline]
pub(crate) fn damp(cur: f32, target: f32, rate: f32, dt: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-rate * dt).exp())
}
