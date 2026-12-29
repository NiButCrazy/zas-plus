//! 把图片文件或文本写入 Windows 剪贴板。

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::core::BOOL;

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

/// `DROPFILES` 头部，对应 Windows 的 `CF_HDROP` 数据格式。
#[repr(C)]
struct DropFiles {
    p_files: u32,
    pt: POINT,
    non_client: BOOL,
    wide: BOOL,
}

/// 复制文本到剪贴板（UTF-16，带结尾 NUL）。
pub fn copiar_texto(hwnd: HWND, texto: &OsStr) -> bool {
    let mut units: Vec<u16> = texto.encode_wide().collect();
    units.push(0);
    let mut bytes = Vec::with_capacity(units.len() * 2);
    for unit in units {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    unsafe { write_clipboard(hwnd, CF_UNICODETEXT, &bytes) }
}

/// 把文件本身以 `CF_HDROP` 写入剪贴板，可在资源管理器中直接粘贴。
pub fn copiar_archivo(hwnd: HWND, ruta: &Path) -> bool {
    let wide: Vec<u16> = ruta.as_os_str().encode_wide().collect();
    let header_size = size_of::<DropFiles>();
    // 路径列表以两个 UTF-16 NUL 结束：一个结束路径，另一个结束列表。
    let total = header_size + (wide.len() + 2) * 2;
    let mut bytes = vec![0u8; total];
    let header = DropFiles {
        p_files: header_size as u32,
        pt: POINT::default(),
        non_client: BOOL(0),
        wide: BOOL(1),
    };
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const header).cast::<u8>(),
            bytes.as_mut_ptr(),
            header_size,
        );
    }
    let offset = header_size;
    for (index, unit) in wide.iter().enumerate() {
        let pos = offset + index * 2;
        bytes[pos..pos + 2].copy_from_slice(&unit.to_le_bytes());
    }
    unsafe { write_clipboard(hwnd, CF_HDROP, &bytes) }
}

unsafe fn write_clipboard(hwnd: HWND, format: u32, bytes: &[u8]) -> bool {
    if bytes.is_empty() || unsafe { OpenClipboard(Some(hwnd)) }.is_err() {
        return false;
    }
    let Ok(memory) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }) else {
        unsafe { _ = CloseClipboard() };
        return false;
    };
    let ptr = unsafe { GlobalLock(memory) };
    if ptr.is_null() {
        unsafe {
            let _ = GlobalFree(Some(memory));
            _ = CloseClipboard();
        }
        return false;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(memory);
    }
    let placed = unsafe {
        EmptyClipboard().is_ok()
            && SetClipboardData(format, Some(HANDLE(memory.0))).is_ok()
    };
    unsafe {
        if !placed {
            let _ = GlobalFree(Some(memory));
        }
        _ = CloseClipboard();
    }
    placed
}