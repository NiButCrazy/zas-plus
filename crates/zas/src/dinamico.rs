//! Funciones de Windows que se cargan recién al usarlas, para no demorar la primera foto.

use crate::gdi;
use crate::idioma::textos;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::{D2D1_CREATION_PROPERTIES, ID2D1Device};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_FEATURE_LEVEL};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::IDCompositionDevice;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DWM_BLURBEHIND, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
use windows::core::{
    BOOL, Error, GUID, HRESULT, HSTRING, Interface, PCSTR, PCWSTR, PWSTR, Result, s, w,
};

pub type Funcion = unsafe extern "system" fn() -> isize;

pub fn funcion(dll: PCWSTR, nombre: PCSTR) -> Result<Funcion> {
    unsafe {
        // Solo desde System32: una DLL plantada junto a las fotos no se carga nunca.
        let dll = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        GetProcAddress(dll, nombre).ok_or_else(Error::from_thread)
    }
}

/// Cambia dónde se busca una biblioteca cuando quien la pide no lo aclara.
pub fn solo_del_sistema() {
    unsafe { _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

// Windows busca `dwmapi.dll` primero en la carpeta del programa si el ejecutable la pide en su tabla
// de importaciones. Por eso no se usan las funciones de la biblioteca `windows`.

pub fn atributo_de_dwm(hwnd: HWND, cual: DWMWINDOWATTRIBUTE, si: bool) -> Result<()> {
    type F = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> HRESULT;
    let si = BOOL::from(si);
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("dwmapi.dll"), s!("DwmSetWindowAttribute"))?);
        f(hwnd, cual.0 as u32, (&raw const si).cast(), size_of::<BOOL>() as u32).ok()
    }
}

pub fn transparencia_de_dwm(hwnd: HWND, pedido: &DWM_BLURBEHIND) -> Result<()> {
    type F = unsafe extern "system" fn(HWND, *const DWM_BLURBEHIND) -> HRESULT;
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("dwmapi.dll"), s!("DwmEnableBlurBehindWindow"))?);
        f(hwnd, pedido).ok()
    }
}

pub fn esperar_a_dwm() -> Result<()> {
    type F = unsafe extern "system" fn() -> HRESULT;
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("dwmapi.dll"), s!("DwmFlush"))?);
        f().ok()
    }
}

/// 动态创建当前进程中已注册的 COM 组件，并在当前线程初始化 COM。
/// 只在需要时加载相关 DLL，避免增加普通图片冷启动成本。
pub fn create_component<T: Interface>(class_id: &GUID) -> Result<T> {
    type Initialize = unsafe extern "system" fn(*const c_void, u32) -> HRESULT;
    type CreateInstance = unsafe extern "system" fn(
        *const GUID,
        *mut c_void,
        u32,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT;
    const COINIT_MULTITHREADED: u32 = 0;
    const CLSCTX_INPROC_SERVER: u32 = 1;
    unsafe {
        let initialize: Initialize =
            std::mem::transmute(funcion(w!("ole32.dll"), s!("CoInitializeEx"))?);
        let create: CreateInstance =
            std::mem::transmute(funcion(w!("ole32.dll"), s!("CoCreateInstance"))?);
        // 同一线程重复初始化没有副作用。
        _ = initialize(std::ptr::null(), COINIT_MULTITHREADED);
        let mut instance = std::ptr::null_mut();
        create(
            class_id,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &T::IID,
            &mut instance,
        )
        .ok()?;
        Ok(T::from_raw(instance))
    }
}

pub fn abrir_en_navegador(hwnd: HWND, direccion: &str) -> Result<()> {
    abrir_con_shell(hwnd, direccion)
}

pub fn abrir_archivo(hwnd: HWND, ruta: &Path) -> Result<()> {
    abrir_con_shell(hwnd, &ruta.to_string_lossy())
}

/// 在资源管理器中打开文件所在目录并选中该文件。
pub fn show_in_folder(hwnd: HWND, path: &Path) -> Result<()> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let opened = unsafe {
        // UI 线程通常还没有初始化 COM；SHOpenFolderAndSelectItems 需要它。
        let com_initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let pidl = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        let opened = if pidl.is_null() {
            false
        } else {
            let result = SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
            ILFree(Some(pidl));
            result
        };
        if com_initialized {
            CoUninitialize();
        }
        opened
    };
    if opened {
        return Ok(());
    }
    // Shell API 不可用时回退到命令行方式。
    let parameters = format!("/select,\"{}\"", path.to_string_lossy());
    execute_shell(hwnd, "explorer.exe", Some(&parameters))
}

/// 使用指定应用打开文件。
pub fn open_with_app(hwnd: HWND, application: &str, path: &Path) -> Result<()> {
    let parameters = format!("\"{}\"", path.to_string_lossy());
    execute_shell(hwnd, application, Some(&parameters))
}

fn abrir_con_shell(hwnd: HWND, destino: &str) -> Result<()> {
    execute_shell(hwnd, destino, None)
}

fn execute_shell(hwnd: HWND, file: &str, parameters: Option<&str>) -> Result<()> {
    type F = unsafe extern "system" fn(HWND, PCWSTR, PCWSTR, PCWSTR, PCWSTR, i32) -> isize;
    const MOSTRAR: i32 = 1; // SW_SHOWNORMAL
    let nada = PCWSTR::null();
    let result = unsafe {
        let f: F = std::mem::transmute(funcion(w!("shell32.dll"), s!("ShellExecuteW"))?);
        let file = HSTRING::from(file);
        let parameters = parameters.map(HSTRING::from);
        let parameters = parameters.as_ref().map_or(nada, |p| PCWSTR(p.as_ptr()));
        f(hwnd, w!("open"), PCWSTR(file.as_ptr()), parameters, nada, MOSTRAR)
    };
    // Hasta 32 es un error; desde ahí, solo significa que salió bien.
    if result > 32 { Ok(()) } else { Err(Error::from_thread()) }
}

pub fn dispositivo_d3d(tipo: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    type F = unsafe extern "system" fn(
        *mut c_void,
        D3D_DRIVER_TYPE,
        HMODULE,
        D3D11_CREATE_DEVICE_FLAG,
        *const D3D_FEATURE_LEVEL,
        u32,
        u32,
        *mut Option<ID3D11Device>,
        *mut D3D_FEATURE_LEVEL,
        *mut Option<ID3D11DeviceContext>,
    ) -> HRESULT;
    let mut d = None;
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("d3d11.dll"), s!("D3D11CreateDevice"))?);
        f(
            std::ptr::null_mut(),
            tipo,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            std::ptr::null(),
            0,
            D3D11_SDK_VERSION,
            &mut d,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
        .ok()?;
    }
    d.ok_or_else(Error::empty)
}

pub fn dispositivo_d2d(dxgi: &IDXGIDevice) -> Result<ID2D1Device> {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *const D2D1_CREATION_PROPERTIES,
        *mut Option<ID2D1Device>,
    ) -> HRESULT;
    let mut d = None;
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("d2d1.dll"), s!("D2D1CreateDevice"))?);
        f(dxgi.as_raw(), std::ptr::null(), &mut d).ok()?;
    }
    d.ok_or_else(Error::empty)
}

pub fn compositor(dxgi: &IDXGIDevice) -> Result<IDCompositionDevice> {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        *mut Option<IDCompositionDevice>,
    ) -> HRESULT;
    let mut d = None;
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("dcomp.dll"), s!("DCompositionCreateDevice"))?);
        f(dxgi.as_raw(), &IDCompositionDevice::IID, &mut d).ok()?;
    }
    d.ok_or_else(Error::empty)
}

pub fn fabrica_de_texto() -> Result<IDWriteFactory> {
    type F = unsafe extern "system" fn(
        DWRITE_FACTORY_TYPE,
        *const GUID,
        *mut Option<IDWriteFactory>,
    ) -> HRESULT;
    let mut d = None;
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("dwrite.dll"), s!("DWriteCreateFactory"))?);
        f(DWRITE_FACTORY_TYPE_SHARED, &IDWriteFactory::IID, &mut d).ok()?;
    }
    d.ok_or_else(Error::empty)
}

pub fn aceptar_arrastre(hwnd: HWND) {
    type F = unsafe extern "system" fn(HWND, BOOL);
    if let Ok(f) = funcion(w!("shell32.dll"), s!("DragAcceptFiles")) {
        unsafe { std::mem::transmute::<Funcion, F>(f)(hwnd, true.into()) }
    }
}

/// Primera ruta de lo que se soltó sobre la ventana.
pub fn archivo_soltado(hdrop: *mut c_void) -> Option<PathBuf> {
    type Consultar = unsafe extern "system" fn(*mut c_void, u32, *mut u16, u32) -> u32;
    type Terminar = unsafe extern "system" fn(*mut c_void);
    unsafe {
        let consultar: Consultar =
            std::mem::transmute(funcion(w!("shell32.dll"), s!("DragQueryFileW")).ok()?);
        let terminar: Terminar =
            std::mem::transmute(funcion(w!("shell32.dll"), s!("DragFinish")).ok()?);
        let largo = consultar(hdrop, 0, std::ptr::null_mut(), 0);
        let mut ruta = vec![0u16; largo as usize + 1];
        let n = consultar(hdrop, 0, ruta.as_mut_ptr(), ruta.len() as u32) as usize;
        terminar(hdrop);
        (n > 0).then(|| OsString::from_wide(&ruta[..n]).into())
    }
}

/// Diálogo de Windows para elegir un color. `None` si se cancela.
pub fn elegir_color(hwnd: HWND, actual: [u8; 3]) -> Option<[u8; 3]> {
    type F = unsafe extern "system" fn(*mut CHOOSECOLORW) -> BOOL;
    let mut propios = [gdi::colorref(actual); 16];
    let mut c = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: gdi::colorref(actual),
        lpCustColors: propios.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("comdlg32.dll"), s!("ChooseColorW")).ok()?);
        f(&mut c).as_bool().then(|| {
            let [r, g, b, _] = c.rgbResult.0.to_le_bytes();
            [r, g, b]
        })
    }
}

/// Diálogo de Windows para elegir una imagen. `None` si se cancela.
pub fn elegir_archivo(hwnd: HWND) -> Option<PathBuf> {
    type F = unsafe extern "system" fn(*mut OPENFILENAMEW) -> BOOL;
    let patrones: Vec<String> = zas_nucleo::EXTENSIONES.iter().map(|e| format!("*.{e}")).collect();
    let t = textos();
    let filtro: Vec<u16> =
        format!("{}\0{}\0{}\0*.*\0\0", t.filtro_imagenes, patrones.join(";"), t.filtro_todos)
            .encode_utf16()
            .collect();
    let mut ruta = vec![0u16; 32 * 1024];
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filtro.as_ptr()),
        lpstrFile: PWSTR(ruta.as_mut_ptr()),
        nMaxFile: ruta.len() as u32,
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    unsafe {
        let f: F = std::mem::transmute(funcion(w!("comdlg32.dll"), s!("GetOpenFileNameW")).ok()?);
        if !f(&mut o).as_bool() {
            return None;
        }
    }
    let n = ruta.iter().position(|&c| c == 0)?;
    Some(OsString::from_wide(&ruta[..n]).into())
}
