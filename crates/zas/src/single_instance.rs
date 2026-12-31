//! 单实例控制：通过会话级命名互斥量限制重复启动，并用 WM_COPYDATA 将图片路径转交给已运行窗口。

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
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
use zas_nucleo::{ArchiveScope, ImageSource};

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
    /// 在已有窗口中打开指定图片（普通文件或 ZIP 条目）。
    Open { source: ImageSource, archive_scope: ArchiveScope },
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
pub fn forward(
    source: Option<&ImageSource>,
    archive_scope: ArchiveScope,
    timeout: Duration,
) -> bool {
    let data: Vec<u16> = match source {
        None => Vec::new(),
        Some(ImageSource::File(p)) => {
            p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
        }
        Some(ImageSource::Zip { archive, entry }) => {
            let mut v: Vec<u16> =
                archive.as_os_str().encode_wide().collect();
            v.push(0);
            v.extend(entry.encode_utf16());
            v.push(0);
            let marker = match archive_scope {
                ArchiveScope::Archive => "archive",
                ArchiveScope::Folder => "folder",
            };
            v.extend(marker.encode_utf16());
            v.push(0);
            v
        }
    };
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
    let mut partes = values.split(|&c| c == 0);
    let primera = partes.next().unwrap_or(&[]);
    if primera.is_empty() {
        return Some(OpenRequest::Activate);
    }
    if let Some(segunda) = partes.next() {
        let Some(tercera) = partes.next() else { return None };
        if partes.next().is_some() || segunda.is_empty() || tercera.is_empty() {
            return None;
        }
        let marker = String::from_utf16(tercera).ok()?;
        let archive_scope = match marker.as_str() {
            "archive" => ArchiveScope::Archive,
            "folder" => ArchiveScope::Folder,
            _ => return None,
        };
        let archivo = PathBuf::from(OsString::from_wide(primera));
        let entrada = String::from_utf16(segunda).ok()?;
        return Some(OpenRequest::Open {
            source: ImageSource::from_zip(archivo, entrada),
            archive_scope,
        });
    }
    Some(OpenRequest::Open {
        source: ImageSource::File(PathBuf::from(OsString::from_wide(primera))),
        archive_scope: ArchiveScope::Folder,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;

    fn parsear(datos: &[u16]) -> Option<OpenRequest> {
        let cds = COPYDATASTRUCT {
            dwData: REQUEST_MAGIC,
            cbData: (datos.len() * size_of::<u16>()) as u32,
            lpData: datos.as_ptr() as *mut _,
        };
        parse_request(LPARAM(&cds as *const _ as isize))
    }

    #[test]
    fn parsea_ruta_simple_zip_y_vacio() {
        assert!(matches!(parsear(&[]), Some(OpenRequest::Activate)));
        let simple: Vec<u16> = "C:\\fotos\\a.png".encode_utf16().chain([0]).collect();
        match parsear(&simple) {
            Some(OpenRequest::Open { source: ImageSource::File(p), archive_scope }) => {
                assert_eq!(p, PathBuf::from("C:\\fotos\\a.png"));
                assert_eq!(archive_scope, ArchiveScope::Folder);
            }
            _ => panic!("esperaba archivo"),
        }
        let mut zip: Vec<u16> = "C:\\fotos\\a.zip".encode_utf16().collect();
        zip.push(0);
        zip.extend("sub\\a.png".encode_utf16());
        zip.push(0);
        zip.extend("archive".encode_utf16());
        zip.push(0);
        match parsear(&zip) {
            Some(OpenRequest::Open {
                source: ImageSource::Zip { archive, entry },
                archive_scope,
            }) => {
                assert_eq!(archive, PathBuf::from("C:\\fotos\\a.zip"));
                assert_eq!(entry, "sub\\a.png");
                assert_eq!(archive_scope, ArchiveScope::Archive);
            }
            _ => panic!("esperaba zip"),
        }
        // 多余的分隔段视为非法数据。
        let malo = [b'C' as u16, 0, b'x' as u16, 0, b'y' as u16, 0];
        assert!(parsear(&malo).is_none());
    }
}


