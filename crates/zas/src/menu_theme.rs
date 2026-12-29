//! 右键菜单主题：按配置跟随 Windows 深浅色模式，并动态调用 uxtheme 接口切换原生菜单主题。

use crate::dinamico::funcion;
use crate::preferencias::{self, MenuTheme};
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use windows::core::{PCSTR, PCWSTR, s, w};

const HKCU: isize = 0x8000_0001_u32 as i32 as isize;
const RRF_RT_REG_DWORD: u32 = 0x10;
const PERSONALIZE_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const APPS_USE_LIGHT_THEME: PCWSTR = w!("AppsUseLightTheme");

// uxtheme.dll 的未公开导出序号，用于控制 Win32 原生弹出菜单的深浅色主题。
const ORD_SET_PREFERRED_APP_MODE: usize = 135;
const ORD_FLUSH_MENU_THEMES: usize = 136;
// PreferredAppMode 枚举值。
const FORCE_DARK: i32 = 2;
const FORCE_LIGHT: i32 = 3;

type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
type FlushMenuThemesFn = unsafe extern "system" fn();
type RegGetValueFn = unsafe extern "system" fn(
    isize,
    PCWSTR,
    PCWSTR,
    u32,
    *mut u32,
    *mut c_void,
    *mut u32,
) -> u32;

static THEME_FUNCS: OnceLock<Option<(SetPreferredAppModeFn, FlushMenuThemesFn)>> = OnceLock::new();
static REG_GET_VALUE: OnceLock<Option<RegGetValueFn>> = OnceLock::new();
static LAST_MODE: AtomicU8 = AtomicU8::new(0);

/// 在打开右键菜单前应用当前配置对应的菜单主题。
pub fn apply_for_menu() {
    let dark = match preferencias::menu_theme() {
        MenuTheme::Auto => system_uses_dark(),
        MenuTheme::Light => false,
        MenuTheme::Dark => true,
    };
    apply(dark);
}

fn apply(dark: bool) {
    let mode = if dark { FORCE_DARK } else { FORCE_LIGHT };
    if LAST_MODE.load(Ordering::Relaxed) == mode as u8 {
        return;
    }
    let Some((set_mode, flush)) = theme_funcs() else {
        return;
    };
    unsafe {
        set_mode(mode);
        flush();
    }
    LAST_MODE.store(mode as u8, Ordering::Relaxed);
}

fn theme_funcs() -> Option<(SetPreferredAppModeFn, FlushMenuThemesFn)> {
    *THEME_FUNCS.get_or_init(|| {
        let set_mode = funcion(
            w!("uxtheme.dll"),
            PCSTR(ORD_SET_PREFERRED_APP_MODE as *const u8),
        )
        .ok()?;
        let flush = funcion(
            w!("uxtheme.dll"),
            PCSTR(ORD_FLUSH_MENU_THEMES as *const u8),
        )
        .ok()?;
        // SAFETY: 两个序号均为 uxtheme.dll 导出的对应函数签名。
        unsafe {
            Some((
                std::mem::transmute::<_, SetPreferredAppModeFn>(set_mode),
                std::mem::transmute::<_, FlushMenuThemesFn>(flush),
            ))
        }
    })
}

/// 读取 Windows 当前应用主题：AppsUseLightTheme 为 0 表示深色模式。
fn system_uses_dark() -> bool {
    let Some(get_value) = reg_get_value() else {
        return false;
    };
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        get_value(
            HKCU,
            PERSONALIZE_KEY,
            APPS_USE_LIGHT_THEME,
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    result == 0 && size == size_of::<u32>() as u32 && value == 0
}

fn reg_get_value() -> Option<RegGetValueFn> {
    *REG_GET_VALUE.get_or_init(|| {
        let f = funcion(w!("kernelbase.dll"), s!("RegGetValueW")).ok()?;
        // SAFETY: kernelbase.dll 的 RegGetValueW 使用该函数签名。
        Some(unsafe { std::mem::transmute::<_, RegGetValueFn>(f) })
    })
}