use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

pub struct InstanceGuard {
    handle: HANDLE,
}

impl InstanceGuard {
    pub fn acquire(name: &str) -> Option<InstanceGuard> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr())) }.ok()?;
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }
        Some(InstanceGuard { handle })
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_blocks_second_acquire() {
        let name = format!(
            "Local\\OzComplexWordTranslatorTestMutex_{}",
            std::process::id()
        );
        let first = InstanceGuard::acquire(&name);
        assert!(first.is_some(), "first acquire should succeed");
        let second = InstanceGuard::acquire(&name);
        assert!(second.is_none(), "second acquire while held should fail");
        drop(first);
        let third = InstanceGuard::acquire(&name);
        assert!(third.is_some(), "acquire after drop should succeed");
    }
}
