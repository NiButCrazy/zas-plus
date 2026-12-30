//! 单实例控制：通过会话级命名互斥量限制重复启动，并用 WM_COPYDATA 将图片路径转交给已运行窗口。

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, WM_COPYDATA,
};
use windows::core::{PCWSTR, w};

const MUTEX_NAME: &str = "Local\\ZasPlus.SingleInstance";
const REQUEST_MAGIC: usize = 0x5A41_5350; // "ZASP"

/// 首个实例持有的互斥量句柄；释放时关闭句柄。
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe { _ = CloseHandle(self.0) };
    }
}

/// 第二个实例转发给已有实例的请求。
pub enum OpenRequest {
    /// 只激活已有窗口。
    Activate,
    /// 在已有窗口中打开指定图片。
    Open(PathBuf),
}

fn wide_name(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 尝试成为唯一实例。`Ok(Some(guard))` 表示当前进程是首个实例；`Ok(None)` 表示已有实例在运行。
pub fn acquire() -> windows::core::Result<Option<InstanceGuard>> {
    let name = wide_name(MUTEX_NAME);
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr()))? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { _ = CloseHandle(handle) };
        return Ok(None);
    }
    Ok(Some(InstanceGuard(handle)))
}

/// 将启动请求发送给已运行的窗口：有图片路径则交给它打开，没有则只激活窗口。
pub fn forward(path: Option<&Path>, timeout: Duration) -> bool {
    let data: Vec<u16> = path
        .map(|p| p.as_os_str().encode_wide().chain(std::iter::once(0)).collect())
        .unwrap_or_default();
    let mut cds = COPYDATASTRUCT {
        dwData: REQUEST_MAGIC,
        cbData: (data.len() * size_of::<u16>()) as u32,
        lpData: if data.is_empty() {
            std::ptr::null_mut()
        } else {
            data.as_ptr() as *mut _
        },
    };
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(hwnd) = unsafe { FindWindowW(w!("Zas"), None) } {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid != 0 {
                // 第二个进程通常由用户刚刚启动，允许已有窗口接管前台。
                let _ = unsafe { AllowSetForegroundWindow(pid) };
            }
            let mut result = 0usize;
            let sent = unsafe {
                SendMessageTimeoutW(
                    hwnd,
                    WM_COPYDATA,
                    WPARAM(0),
                    LPARAM(&raw mut cds as isize),
                    SMTO_ABORTIFHUNG,
                    3000,
                    Some(&mut result),
                )
            };
            if sent.0 != 0 && result != 0 {
                return true;
            }
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 从 `WM_COPYDATA` 的 `lParam` 中解析请求；数据格式不符时返回 `None`。
pub fn parse_request(lp: LPARAM) -> Option<OpenRequest> {
    if lp.0 == 0 {
        return None;
    }
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != REQUEST_MAGIC {
        return None;
    }
    if cds.cbData == 0 {
        return Some(OpenRequest::Activate);
    }
    if cds.lpData.is_null()
        || !cds.cbData.is_multiple_of(size_of::<u16>() as u32)
        || cds.cbData > 1024 * 1024
    {
        return None;
    }
    let len = cds.cbData as usize / size_of::<u16>();
    let values = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, len) };
    let values = values.strip_suffix(&[0]).unwrap_or(values);
    if values.is_empty() {
        return Some(OpenRequest::Activate);
    }
    Some(OpenRequest::Open(PathBuf::from(OsString::from_wide(values))))
}
