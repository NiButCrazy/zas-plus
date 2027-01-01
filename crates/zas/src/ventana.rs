//! La ventana de Windows: crea, traduce mensajes en acciones y ofrece utilidades a `App`.

use crate::actions::execute_shortcut;
use crate::adelanto;
use crate::app::{App, Mensaje, Opciones, encargar_gpu};
use crate::idioma::{self, Idioma, textos};
use crate::keymap::{self, Action as KeyAction};
use crate::menu::{self, Accion};
use crate::preferencias::{self, AlAbrir, Aspecto, Lugar};
use crate::tiempos::marcar;
use crate::{apertura, dinamico, gdi, single_instance};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};
use zas_nucleo::{AlphaBackground, AlphaMode, ArchiveScope, Cargador, ImageSource, zip_source};

pub const T_ESPERA: usize = 1;
pub const T_ROTULO: usize = 2;
pub const T_CUADRO: usize = 3;
pub const T_GPU: usize = 4;
pub const T_VUELO: usize = 5;
pub const T_TOAST: usize = 6;
pub const T_PRELOAD: usize = 7;
const T_ACRILICO: usize = 8;
const WM_MENSAJE: u32 = WM_APP;
/// `WS_CLIPCHILDREN`: lo que pinte la ventana no pisa el lienzo de la GPU.
const ESTILO_VENTANA: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 | WS_CLIPCHILDREN.0);
/// 去掉标题栏，但保留系统边框和原生缩放能力。
const ESTILO_SIN_TITULO: WINDOW_STYLE =
    WINDOW_STYLE((WS_OVERLAPPEDWINDOW.0 & !WS_CAPTION.0) | WS_CLIPCHILDREN.0);
const ESTILO_COMPLETA: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CLIPCHILDREN.0);

static VENTANA: AtomicIsize = AtomicIsize::new(0);
/// 第一帧显示完成后再启用标题栏亚克力，避免首帧整窗透出亚克力。
static ACRILICO_LISTO: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static RECIBIDOS: RefCell<Option<mpsc::Receiver<Mensaje>>> = const { RefCell::new(None) };
    static ARRASTRE: Cell<Option<Arrastre>> = const { Cell::new(None) };
    /// El borde de la ventana está siendo arrastrado: la foto se recarga al soltarlo.
    static REDIMENSIONANDO: Cell<bool> = const { Cell::new(false) };
    /// Cuándo se cerró el menú sin elegir nada: el clic que lo cierra no pide otra cosa.
    static MENU_CERRADO: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Cuándo se salió de la pantalla completa con un clic: puede ser la mitad de un doble clic.
    static SALIDA: Cell<Option<Instant>> = const { Cell::new(None) };
    /// 当前会话是否使用无标题栏窗口；全屏时切换只更新该状态，回到窗口后生效。
    static SIN_TITULO: Cell<bool> = const { Cell::new(false) };
    /// 启动创建窗口后正在补应用无标题栏布局。
    static TITLELESS_LAYOUT: Cell<bool> = const { Cell::new(false) };
    /// 是否已经为当前窗口注册了鼠标离开跟踪。
    static TRACKING_MOUSE: Cell<bool> = const { Cell::new(false) };
    /// App 尚未建立或暂时被借用时收到的单实例打开请求，等可以安全处理时再执行。
    static PENDING_OPEN: RefCell<Option<(ImageSource, ArchiveScope)>> = const { RefCell::new(None) };
    static PENDING_FOCUS: Cell<bool> = const { Cell::new(false) };
}

/// Qué se mueve con el botón apretado, y la última posición del ratón.
#[derive(Clone, Copy)]
enum Arrastre {
    /// La foto ampliada, dentro de la ventana.
    Foto(i32, i32),
    /// La ventana entera, tomada desde cualquier parte. Hasta que el ratón no se aleja es un clic.
    Ventana(i32, i32),
    /// Nada: a pantalla completa, un clic fuera de la foto pasa a la ventana.
    Salida(i32, i32),
}

/// Entrega mensajes a la ventana desde cualquier hilo.
#[derive(Clone)]
pub struct Buzon(mpsc::Sender<Mensaje>);

impl Buzon {
    pub fn enviar(&self, m: Mensaje) {
        _ = self.0.send(m);
        // Antes de que exista la ventana alcanza con encolarlo: se revisa al empezar.
        let hwnd = VENTANA.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe { _ = PostMessageW(Some(HWND(hwnd as _)), WM_MENSAJE, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// Windows llama a `procedimiento` dentro de algunas funciones que `App` usa. En ese caso `App`
/// ya está tomada y el mensaje recibe el trato por defecto.
pub(crate) fn con_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Muchos programas (carteles de FPS, retoques de escritorio) se cargan dentro de cada proceso que
/// abre una ventana, y hacen esperar a la foto: se midieron más de 100 ms por uno solo. Windows
/// permite rechazarlos, pero solo antes de crear la primera ventana.
fn rechazar_intrusos() {
    // DisableExtensionPoints. Si Windows no lo acepta, Zas funciona igual, solo que más lento.
    politica(ProcessExtensionPointDisablePolicy, 1);
}

/// Lo que carguen Windows y sus componentes dentro de Zas sale de System32: ni de la carpeta del
/// programa, que puede ser la de descargas, ni de la de las fotos.
fn solo_bibliotecas_del_sistema() {
    dinamico::solo_del_sistema();
    // Windows reenvía algunas funciones a otra biblioteca, que busca por su cuenta. Las tres reglas:
    // nada de la red (1), nada escrito por un programa de baja confianza (2) y System32 primero (4).
    politica(ProcessImageLoadPolicy, 1 | 2 | 4);
}

fn politica(cual: PROCESS_MITIGATION_POLICY, valor: u32) {
    unsafe {
        _ = SetProcessMitigationPolicy(cual, (&raw const valor).cast(), size_of_val(&valor));
    }
}

pub fn ejecutar() {
    if std::env::args_os().skip(1).any(|a| a.to_str() == Some("--reset")) {
        preferencias::restablecer();
        keymap::restablecer();
        return;
    }
    marcar("inicio");
    solo_bibliotecas_del_sistema();
    rechazar_intrusos();
    let (pantalla, cursor) = pantalla_del_cursor();
    let opciones = leer_opciones(cursor);
    // 测量用途的调用允许多开，避免影响基准测试；普通启动按配置检查单实例。
    let medicion = std::env::args_os()
        .skip(1)
        .any(|a| matches!(a.to_str(), Some("--pintor" | "--tiempos")));
    let _instance_guard = if preferencias::single_instance() && !medicion {
        match single_instance::acquire() {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => {
                let forwarded = single_instance::forward(
                    opciones.foto.as_ref(),
                    opciones.archive_scope,
                    Duration::from_secs(3),
                );
                if forwarded {
                    return;
                }
                // 已有实例在等待期间退出时，重新尝试成为首个实例；仍被占用则安静退出。
                match single_instance::acquire() {
                    Ok(Some(guard)) => Some(guard),
                    _ => return,
                }
            }
            Err(_) => None,
        }
    } else {
        None
    };
    SIN_TITULO.set(preferencias::titleless());
    // La bienvenida es siempre una ventana; las fotos, según lo elegido.
    let completa = opciones.foto.is_some() && !opciones.en_ventana;
    let lugar = if completa { None } else { preferencias::lugar().filter(alcanzable) };
    let (tx, rx) = mpsc::channel();
    let buzon = Buzon(tx);
    RECIBIDOS.set(Some(rx));

    // La foto empieza a cargar antes de crear la ventana.
    let avisar = buzon.clone();
    let lista = move || {
        adelanto::llego();
        avisar.enviar(Mensaje::FotoLista);
    };
    let cargador = if let Some(foto) = &opciones.foto {
        let cargador = Cargador::con_adelanto(lista, adelanto::pintar);
        let r = if completa { pantalla.rcMonitor } else { centrado(&pantalla.rcWork) };
        let destino = lugar
            .map_or(((r.right - r.left) as usize, (r.bottom - r.top) as usize), |l| l.interior);
        cargador.pedir_con_fondo(
            vec![foto.clone()],
            destino,
            AlphaBackground::new(AlphaMode::Checkerboard, opciones.aspecto.color),
            0,
        );
        cargador
    } else {
        // Al elegir desde la bienvenida ya no hay franjas que adelantar.
        Cargador::nuevo(lista)
    };

    let con_gpu = opciones.foto.is_some() && opciones.necesita_compositor();
    if con_gpu {
        encargar_gpu(&buzon, true, Duration::ZERO);
    }

    let hwnd = match crear(&pantalla, completa, lugar) {
        Ok(h) => h,
        Err(e) => {
            let texto = HSTRING::from(format!("{}\n\n{e}", textos().sin_ventana));
            unsafe { MessageBoxW(None, &texto, w!("Zas"), MB_OK | MB_ICONERROR) };
            return;
        }
    };
    marcar("ventana");
    VENTANA.store(hwnd.0 as isize, Ordering::SeqCst);
    APP.set(Some(App::nueva(hwnd, buzon, cargador, opciones, con_gpu)));
    con_app(App::empezar);
    atender_pendiente(hwnd);

    unsafe {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    // Cerrar también es instantáneo: no espera a los hilos que decodifican ni a que se descargue
    // Direct3D, que puede dejar el proceso colgado sin ventana. A esta altura no hay nada por guardar.
    unsafe { _ = TerminateProcess(GetCurrentProcess(), 0) };
}

fn leer_opciones(cursor: POINT) -> Opciones {
    let mut o = Opciones::default();
    let (mut efecto, mut medicion) = (None, false);
    let mut ruta_config = None;
    let mut sin_config = false;
    let mut posicionales: Vec<PathBuf> = Vec::new();
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let normalizados: Vec<std::ffi::OsString> = match crate::extensions::forward_args(&raw_args) {
        Some(rutas) => rutas.into_iter().map(std::ffi::OsString::from).collect(),
        None => raw_args,
    };
    let mut args = normalizados.into_iter();
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--pintor") => {
                match args.next().as_ref().and_then(|p| p.to_str()) {
                    Some("traslucido") => o.aspecto.transparencia = 40,
                    Some("efecto") => o.efecto = Some((apertura::DURACION, cursor)),
                    _ => {}
                }
                medicion = true;
            }
            Some("--efecto") => {
                efecto = Some(milisegundos(args.next()));
            }
            Some("--demora-gpu") => o.demora_gpu = milisegundos(args.next()),
            Some("--tiempos") => o.tiempos = args.next().map(PathBuf::from),
            Some("--config") => ruta_config = args.next().map(PathBuf::from),
            Some("--no-config") => sin_config = true,
            // 位置参数先收集，循环结束后再按“普通图片 / ZIP 路径 + 包内路径”解析。
            _ => posicionales.push(a.into()),
        }
    }
    if let Some((foto, archive_scope)) = zas_nucleo::zip_source::source_from_args(&posicionales) {
        o.foto = Some(foto);
        o.archive_scope = archive_scope;
    }
    if medicion {
        preferencias::iniciar(None, true);
        keymap::iniciar(None, true);
        if posicionales.len() == 1 {
            ajustar_primera_imagen_zip(&mut o);
        }
        return o; // como recién instalado, salvo lo que se quiera medir
    }
    preferencias::iniciar(ruta_config.as_deref(), sin_config);
    keymap::iniciar(ruta_config.as_deref(), sin_config);
    if posicionales.len() == 1 {
        ajustar_primera_imagen_zip(&mut o);
    }
    o.en_ventana = preferencias::abrir_en_ventana();
    o.aspecto = preferencias::aspecto();
    let dura = efecto.or_else(|| preferencias::efecto().then_some(apertura::DURACION));
    o.efecto = dura.filter(|d| !d.is_zero()).map(|d| (d, cursor));
    o
}

fn milisegundos(argumento: Option<std::ffi::OsString>) -> Duration {
    Duration::from_millis(argumento.and_then(|v| v.to_str()?.parse().ok()).unwrap_or(0))
}

/// 仅传入压缩包时，按当前配置的排序方式选择首张图片。
fn ajustar_primera_imagen_zip(o: &mut Opciones) {
    let Some(ImageSource::Zip { archive, entry }) = o.foto.as_mut() else { return };
    let modo = match preferencias::sort_mode() {
        zas_nucleo::SortMode::Explorer => zas_nucleo::SortMode::Default,
        otro => otro,
    };
    let spec = zas_nucleo::SortSpec::for_mode(modo, preferencias::sort_reverse());
    if let Some(primera) = zas_nucleo::Galeria::first_zip_entry(archive, &spec) {
        *entry = primera;
    }
}

/// La pantalla donde se hizo doble clic y el punto exacto.
fn pantalla_del_cursor() -> (MONITORINFO, POINT) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut p = POINT::default();
    unsafe {
        _ = GetCursorPos(&mut p);
        _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY), &mut info);
    }
    (info, p)
}

/// A pantalla completa, o como ventana común en su último lugar; la primera vez, centrada.
fn crear(pantalla: &MONITORINFO, completa: bool, lugar: Option<Lugar>) -> Result<HWND> {
    let r = match lugar {
        _ if completa => pantalla.rcMonitor,
        Some(l) => l.marco,
        None => centrado(&pantalla.rcWork),
    };
    let mut estilo = if completa { ESTILO_COMPLETA } else { window_style() };
    if lugar.is_some_and(|l| l.maximizada) && !preferencias::forzar_ventana_normal() {
        estilo |= WS_MAXIMIZE;
    }
    unsafe {
        let modulo = GetModuleHandleW(None)?;
        let cursor = LoadCursorW(None, IDC_ARROW)?;
        let iconos = (icono(SM_CXICON), icono(SM_CXSMICON));
        marcar("iconos");
        let clase = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(procedimiento),
            hInstance: modulo.into(),
            hCursor: cursor,
            hIcon: iconos.0,
            hIconSm: iconos.1,
            lpszClassName: w!("Zas"),
            ..Default::default()
        };
        RegisterClassExW(&clase);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("Zas"),
            w!("Zas"),
            estilo,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(modulo.into()),
            None,
        )?;
        // Windows 创建普通窗口时会把已去掉的标题栏补回来，仅对无标题栏窗口在创建后重新应用目标样式。
        if !completa && SIN_TITULO.get() {
            TITLELESS_LAYOUT.set(true);
            let old_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let keep = old_style & (WS_VISIBLE.0 | WS_MAXIMIZE.0 | WS_MINIMIZE.0);
            let style = WINDOW_STYLE(window_style().0 | keep);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style.0 as isize);
            let outer = if let Some(l) = lugar.filter(|l| !l.maximizada) {
                outer_rect_from_client_size(
                    hwnd,
                    style,
                    l.interior,
                    (l.marco.left, l.marco.top),
                )
            } else {
                r
            };
            let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
            _ = SetWindowPos(
                hwnd,
                None,
                outer.left,
                outer.top,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            TITLELESS_LAYOUT.set(false);
        }
        marcar("creada");
        // La animación de apertura de Windows retrasaría la foto.
        for atributo in [DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE] {
            _ = dinamico::atributo_de_dwm(hwnd, atributo, true);
        }
        ACRILICO_LISTO.store(false, Ordering::Relaxed);
        aplicar_fondo_titulo(hwnd, preferencias::aspecto().color);
        Ok(hwnd)
    }
}

fn icono(lado: SYSTEM_METRICS_INDEX) -> HICON {
    unsafe {
        let modulo = GetModuleHandleW(None).unwrap_or_default();
        let lado = GetSystemMetrics(lado);
        LoadImageW(Some(modulo.into()), PCWSTR(1 as _), IMAGE_ICON, lado, lado, LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

/// 重新应用箭头光标，避免 GPU 子窗口出现时短暂回到系统的忙碌光标。
fn reset_arrow_cursor() {
    if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_ARROW) } {
        unsafe { SetCursor(Some(cursor)) };
    }
}

/// Superficie de la GPU: cubre la ventana, nace oculta y deja pasar el ratón.
pub fn crear_lienzo(padre: HWND, (ancho, alto): (usize, usize)) -> Result<HWND> {
    unsafe {
        let modulo = GetModuleHandleW(None)?;
        let cursor = LoadCursorW(None, IDC_ARROW)?;
        let clase = WNDCLASSW {
            lpfnWndProc: Some(procedimiento_lienzo),
            hInstance: modulo.into(),
            hCursor: cursor,
            lpszClassName: w!("ZasLienzo"),
            ..Default::default()
        };
        RegisterClassW(&clase); // la segunda vez falla sin consecuencias
        CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            w!("ZasLienzo"),
            None,
            WS_CHILD,
            0,
            0,
            ancho as i32,
            alto as i32,
            Some(padre),
            None,
            Some(modulo.into()),
            None,
        )
    }
}

extern "system" fn procedimiento_lienzo(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_SETCURSOR => {
            reset_arrow_cursor();
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { _ = ValidateRect(Some(h), None) };
            con_app(App::pintar);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Ventana lisa, invisible para el ratón, el teclado y la barra de tareas.
pub fn crear_de_paso(r: &RECT, color: [u8; 3]) -> Result<HWND> {
    unsafe {
        let modulo = GetModuleHandleW(None)?;
        let clase = WNDCLASSW {
            lpfnWndProc: Some(procedimiento_de_paso),
            hInstance: modulo.into(),
            hbrBackground: CreateSolidBrush(gdi::colorref(color)),
            lpszClassName: w!("ZasApertura"),
            ..Default::default()
        };
        RegisterClassW(&clase); // la segunda vez falla sin consecuencias
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZasApertura"),
            None,
            WS_POPUP,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(modulo.into()),
            None,
        )?;
        _ = dinamico::atributo_de_dwm(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, true);
        _ = ShowWindow(hwnd, SW_SHOWNA);
        Ok(hwnd)
    }
}

extern "system" fn procedimiento_de_paso(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

pub fn con_opacidad(hwnd: HWND, opacidad: u8) {
    unsafe { _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), opacidad, LWA_ALPHA) };
}

/// La ventana sin sus bordes, en coordenadas de pantalla.
pub fn interior(hwnd: HWND) -> RECT {
    let (ancho, alto) = tamano(hwnd);
    let mut p = POINT::default();
    unsafe { _ = ClientToScreen(hwnd, &mut p) };
    RECT { left: p.x, top: p.y, right: p.x + ancho as i32, bottom: p.y + alto as i32 }
}

/// Hace que Windows respete la opacidad de cada píxel en vez de dar la ventana por opaca.
pub fn transparentar(hwnd: HWND, si: bool) {
    unsafe {
        // Una región vacía: solo interesa la transparencia, sin desenfoque.
        let region = CreateRectRgn(0, 0, -1, -1);
        let pedido = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: si.into(),
            hRgnBlur: region,
            fTransitionOnMaximized: false.into(),
        };
        if let Err(e) = dinamico::transparencia_de_dwm(hwnd, &pedido) {
            registrar(&format!("sin transparencia: {e}"));
        }
        _ = DeleteObject(region.into());
    }
}

pub fn acomodar_lienzo(lienzo: HWND, (ancho, alto): (usize, usize)) {
    let opciones = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE;
    unsafe { _ = SetWindowPos(lienzo, None, 0, 0, ancho as i32, alto as i32, opciones) };
}

pub fn revelar_lienzo(lienzo: HWND) {
    unsafe { _ = ShowWindow(lienzo, SW_SHOWNA) };
    reset_arrow_cursor();
}

pub fn destruir(ventana: HWND) {
    unsafe { _ = DestroyWindow(ventana) };
}

fn centrado(area: &RECT) -> RECT {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let (mx, my) = (w / 6, h / 6);
    RECT {
        left: area.left + mx,
        top: area.top + my,
        right: area.right - mx,
        bottom: area.bottom - my,
    }
}

extern "system" fn procedimiento(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let punto = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
    let en_foto = (punto.0 as f64, punto.1 as f64);
    let atendido = match msg {
        // Sin borrado previo: evita un destello del fondo antes de la foto.
        WM_ERASEBKGND => return LRESULT(1),
        // 无标题栏时顶部系统默认多留了一块非客户区，收齐到与左右一致的细边框。
        WM_NCCALCSIZE if wp.0 != 0 && titleless_frame_active(hwnd) => unsafe {
            let params = lp.0 as *mut NCCALCSIZE_PARAMS;
            let window_top = (*params).rgrc[0].top;
            let result = DefWindowProcW(hwnd, msg, wp, lp);
            if let Some((_, visible_border)) = titleless_top_metrics(hwnd) {
                let desired_top = window_top + visible_border;
                if desired_top < (*params).rgrc[0].top {
                    (*params).rgrc[0].top = desired_top;
                }
            }
            return result;
        },
        // 顶部被收进客户区后，补回顶部及两角的边缘缩放命中区域。
        WM_NCHITTEST if titleless_frame_active(hwnd) => {
            if let Some(hit) = titleless_top_hit(hwnd, punto) {
                return hit;
            }
            None
        }
        WM_MENSAJE => {
            // Se saca de a uno, sin retener el canal mientras se atiende.
            while let Some(m) =
                RECIBIDOS.with_borrow(|r| r.as_ref().and_then(|r| r.try_recv().ok()))
            {
                con_app(|a| a.recibir(m));
            }
            atender_pendiente(hwnd);
            Some(())
        }
        WM_PAINT => {
            // Sin región pendiente, es un cuadro que pidió `repintar_sin_borrar`.
            let borrada = unsafe {
                let r = GetUpdateRect(hwnd, None, false).as_bool();
                _ = ValidateRect(Some(hwnd), None);
                r
            };
            con_app(|a| a.repintar(borrada))
        }
        WM_TIMER if wp.0 == T_ACRILICO => {
            unsafe { _ = KillTimer(Some(hwnd), wp.0) };
            ACRILICO_LISTO.store(true, Ordering::Relaxed);
            let color = con_app(|a| a.aspecto().color)
                .unwrap_or_else(|| preferencias::aspecto().color);
            aplicar_fondo_titulo(hwnd, color);
            Some(())
        }
        WM_TIMER => {
            unsafe { _ = KillTimer(Some(hwnd), wp.0) };
            con_app(|a| a.vencio(wp.0))
        }
        WM_KEYDOWN => tecla(hwnd, VIRTUAL_KEY(wp.0 as u16), lp.0 & (1 << 30) != 0),
        WM_SYSKEYDOWN => tecla(hwnd, VIRTUAL_KEY(wp.0 as u16), lp.0 & (1 << 30) != 0),
        WM_MOUSEWHEEL => {
            let delta = (wp.0 >> 16) as i16;
            if delta == 0 {
                return LRESULT(0);
            }
            let button = if delta > 0 {
                keymap::MouseButton::WheelUp
            } else {
                keymap::MouseButton::WheelDown
            };
            let (ctrl, alt, shift) = pressed_modifiers();
            match keymap::action_for_mouse(button, ctrl, alt, shift) {
                Some(action) => {
                    // La rueda informa la posición en la pantalla, no en la ventana.
                    let mut p = POINT { x: punto.0, y: punto.1 };
                    unsafe { _ = ScreenToClient(hwnd, &mut p) };
                    let factor = (delta as f64).abs() / WHEEL_DELTA as f64;
                    execute_shortcut(
                        hwnd,
                        action,
                        false,
                        Some((p.x as f64, p.y as f64)),
                        factor,
                    )
                }
                None => Some(()),
            }
        }
        WM_XBUTTONDOWN => {
            let button = if (wp.0 >> 16) as u16 == XBUTTON1 {
                keymap::MouseButton::Back
            } else {
                keymap::MouseButton::Forward
            };
            let (ctrl, alt, shift) = pressed_modifiers();
            match keymap::action_for_mouse(button, ctrl, alt, shift) {
                Some(action) => execute_shortcut(hwnd, action, false, None, 1.0),
                None => Some(()),
            }
        }
        WM_LBUTTONDOWN => {
            if con_app(|a| a.click_button(en_foto)) == Some(true) {
                return LRESULT(0);
            }
            let completa = a_pantalla_completa(hwnd);
            let fuera = con_app(|a| !a.en_bienvenida() && !a.cae_en_la_foto(en_foto));
            if completa && fuera == Some(true) {
                if !hace_menos(MENU_CERRADO.get(), Duration::from_millis(150)) {
                    ARRASTRE.set(Some(Arrastre::Salida(punto.0, punto.1)));
                }
            } else if con_app(|a| a.arrastrable()) == Some(true) {
                ARRASTRE.set(Some(Arrastre::Foto(punto.0, punto.1)));
                unsafe { SetCapture(hwnd) };
            } else if !completa {
                ARRASTRE.set(Some(Arrastre::Ventana(punto.0, punto.1)));
            }
            Some(())
        }
        WM_MOUSEMOVE => {
            if wp.0 & 0x0001 == 0 {
                con_app(|a| a.release_button_press());
            }
            if !TRACKING_MOUSE.get() {
                TRACKING_MOUSE.set(true);
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { _ = TrackMouseEvent(&mut tme) };
            }
            if ARRASTRE.get().is_none() {
                con_app(|a| a.set_pointer(Some((punto.0 as f32, punto.1 as f32))));
            }
            match ARRASTRE.get() {
                Some(Arrastre::Foto(x, y)) => {
                    ARRASTRE.set(Some(Arrastre::Foto(punto.0, punto.1)));
                    con_app(|a| a.arrastrar(punto.0 - x, punto.1 - y));
                }
                Some(Arrastre::Ventana(x, y)) => llevar_ventana(hwnd, (x, y), punto, wp),
                // Si se mueve ya no es un clic, y desde ahí también se puede correr la foto ampliada.
                Some(Arrastre::Salida(x, y)) if se_alejo((x, y), punto) => {
                    let foto = con_app(|a| a.arrastrable()) == Some(true);
                    ARRASTRE.set(foto.then_some(Arrastre::Foto(punto.0, punto.1)));
                    if foto {
                        unsafe { SetCapture(hwnd) };
                    }
                }
                Some(Arrastre::Salida(..)) => {}
                None => {}
            }
            Some(())
        }
        WM_LBUTTONUP => {
            con_app(|a| a.release_button_press());
            let arrastre = ARRASTRE.take();
            if let Some(Arrastre::Foto(..)) = arrastre {
                unsafe { _ = ReleaseCapture() };
            } else if let Some(Arrastre::Salida(..)) = arrastre {
                SALIDA.set(Some(Instant::now()));
                alternar_pantalla_completa(hwnd);
            } else if con_app(|a| a.en_bienvenida()) == Some(true) {
                elegir(hwnd);
            }
            Some(())
        }
        WM_CONTEXTMENU => {
            let (ctrl, alt, shift) = pressed_modifiers();
            match keymap::action_for_mouse(keymap::MouseButton::Right, ctrl, alt, shift) {
                Some(KeyAction::Menu) => abrir_menu(hwnd, punto),
                Some(action) => {
                    let client_point = if punto == (-1, -1) {
                        None
                    } else {
                        let mut p = POINT { x: punto.0, y: punto.1 };
                        unsafe { _ = ScreenToClient(hwnd, &mut p) };
                        Some((p.x as f64, p.y as f64))
                    };
                    execute_shortcut(hwnd, action, false, client_point, 1.0)
                }
                None => Some(()),
            }
        }
        WM_CAPTURECHANGED => {
            ARRASTRE.set(None);
            con_app(|a| a.release_button_press());
            Some(())
        }
        0x02A3 => { // WM_MOUSELEAVE
            TRACKING_MOUSE.set(false);
            con_app(|a| a.release_button_press());
            if ARRASTRE.get().is_none() {
                con_app(|a| a.set_pointer(None));
            }
            Some(())
        }
        // La ventana recién aparecida puede quedar justo con un botón bajo el cursor.
        WM_LBUTTONDBLCLK | WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK
            if hace_menos(SALIDA.get(), Duration::from_millis(600)) =>
        {
            Some(())
        }
        WM_LBUTTONDBLCLK => {
            if con_app(|a| a.double_click_button(en_foto)) == Some(true) {
                return LRESULT(0);
            }
            let (ctrl, alt, shift) = pressed_modifiers();
            match keymap::action_for_mouse(keymap::MouseButton::Double, ctrl, alt, shift) {
                Some(action) => execute_shortcut(hwnd, action, false, Some(en_foto), 1.0),
                None => Some(()),
            }
        }
        WM_DROPFILES => {
            if let Some(ruta) = dinamico::archivo_soltado(wp.0 as _) {
                let mut source = zip_source::source_from_path(&ruta);
                let scope = if source.is_zip() {
                    let modo = match preferencias::sort_mode() {
                        zas_nucleo::SortMode::Explorer => zas_nucleo::SortMode::Default,
                        otro => otro,
                    };
                    let spec =
                        zas_nucleo::SortSpec::for_mode(modo, preferencias::sort_reverse());
                    if let ImageSource::Zip { archive, entry } = &mut source
                        && let Some(primera) = zas_nucleo::Galeria::first_zip_entry(archive, &spec)
                    {
                        *entry = primera;
                    }
                    ArchiveScope::Archive
                } else {
                    ArchiveScope::Folder
                };
                abrir_y_aplicar(hwnd, source, scope);
                unsafe { _ = SetForegroundWindow(hwnd) };
            }
            Some(())
        }
        WM_COPYDATA => {
            let accepted = match single_instance::parse_request(lp) {
                Some(single_instance::OpenRequest::Open { source, archive_scope }) => {
                    if abrir_y_aplicar(hwnd, source.clone(), archive_scope).is_none() {
                        PENDING_OPEN.with_borrow_mut(|p| *p = Some((source, archive_scope)));
                        PENDING_FOCUS.set(true);
                        unsafe { _ = PostMessageW(Some(hwnd), WM_MENSAJE, WPARAM(0), LPARAM(0)) };
                    } else {
                        traer_al_frente(hwnd);
                    }
                    1
                }
                Some(single_instance::OpenRequest::Activate) => {
                    if con_app(|_| ()).is_none() {
                        PENDING_FOCUS.set(true);
                        unsafe { _ = PostMessageW(Some(hwnd), WM_MENSAJE, WPARAM(0), LPARAM(0)) };
                    } else {
                        traer_al_frente(hwnd);
                    }
                    1
                }
                None => 0,
            };
            return LRESULT(accepted);
        }
        WM_ENTERSIZEMOVE => {
            REDIMENSIONANDO.set(true);
            Some(())
        }
        WM_EXITSIZEMOVE => {
            REDIMENSIONANDO.set(false);
            con_app(|a| a.cambiar_tamano(true))
        }
        WM_SIZE => con_app(|a| a.cambiar_tamano(!REDIMENSIONANDO.get())),
        WM_DPICHANGED => {
            // Windows propone el rectángulo que conserva el tamaño aparente.
            unsafe {
                let r = *(lp.0 as *const RECT);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            Some(())
        }
        WM_DESTROY => {
            recordar_lugar(hwnd);
            terminar();
            Some(())
        }
        _ => None,
    };
    if atendido.is_some() { LRESULT(0) } else { unsafe { DefWindowProcW(hwnd, msg, wp, lp) } }
}

fn pressed_modifiers() -> (bool, bool, bool) {
    let key_down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
    (key_down(VK_CONTROL), key_down(VK_MENU), key_down(VK_SHIFT))
}

fn tecla(hwnd: HWND, vk: VIRTUAL_KEY, repetida: bool) -> Option<()> {
    let (ctrl, alt, shift) = pressed_modifiers();
    let action = keymap::action_for(vk, ctrl, alt, shift)?;
    execute_shortcut(hwnd, action, repetida, None, 1.0)
}

/// El diálogo atiende mensajes por su cuenta, así que corre con `App` libre.
pub(crate) fn elegir(hwnd: HWND) {
    if let Some(ruta) = dinamico::elegir_archivo(hwnd) {
        abrir_y_aplicar(hwnd, ImageSource::File(ruta), ArchiveScope::Folder);
    }
}

/// 打开新图片后按 open_mode 切换窗口显示方式。
fn aplicar_modo_al_abrir(hwnd: HWND) {
    match preferencias::modo_al_abrir() {
        AlAbrir::Ventana => {
            if a_pantalla_completa(hwnd) {
                alternar_pantalla_completa(hwnd);
            }
            unsafe {
                if IsZoomed(hwnd).as_bool() {
                    _ = ShowWindow(hwnd, SW_RESTORE);
                }
            }
        }
        AlAbrir::Completa => {
            if !a_pantalla_completa(hwnd) {
                alternar_pantalla_completa(hwnd);
            }
        }
        AlAbrir::Ultima => {}
    }
}

fn abrir_y_aplicar(hwnd: HWND, ruta: ImageSource, archive_scope: ArchiveScope) -> Option<()> {
    let abierto = con_app(|a| a.abrir(ruta, archive_scope));
    if abierto.is_some() {
        aplicar_modo_al_abrir(hwnd);
    }
    abierto
}

fn a_pantalla_completa(hwnd: HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_POPUP.0 != 0 }
}

/// 根据当前会话状态返回普通窗口样式：无标题栏或系统默认标题栏。
fn window_style() -> WINDOW_STYLE {
    if SIN_TITULO.get() { ESTILO_SIN_TITULO } else { ESTILO_VENTANA }
}

/// 按配置为带系统标题栏的普通窗口启用或关闭 Windows 11 亚克力标题栏。
pub(crate) fn aplicar_fondo_titulo(hwnd: HWND, color: [u8; 3]) {
    let activo = preferencias::titlebar_acrylic()
        && ACRILICO_LISTO.load(Ordering::Relaxed)
        && !SIN_TITULO.get()
        && !a_pantalla_completa(hwnd);
    // 关闭时恢复系统默认背景，避免显式 NONE 把原版深色标题栏变成纯黑。
    let fondo = if activo { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_AUTO };
    // 自定义标题栏颜色会覆盖亚克力背景材质，仅在未开启亚克力时使用背景颜色。
    // 开启亚克力但首帧尚未完成时，用接近亚克力的标题栏颜色过渡，避免明显闪变。
    let caption = if activo {
        COLORREF(DWMWA_COLOR_DEFAULT)
    } else if preferencias::titlebar_acrylic() {
        COLORREF(0x00545454)
    } else {
        gdi::colorref(color)
    };
    unsafe {
        _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            (&raw const caption).cast(),
            size_of::<COLORREF>() as u32,
        );
        _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const fondo).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        );
    }
}

/// 当前窗口是否处于普通窗口的无标题栏状态。
fn titleless_frame_active(hwnd: HWND) -> bool {
    if !SIN_TITULO.get()
        || (VENTANA.load(Ordering::SeqCst) == 0 && !TITLELESS_LAYOUT.get())
    {
        return false;
    }
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        style & WS_CAPTION.0 == 0 && style & WS_POPUP.0 == 0 && !IsZoomed(hwnd).as_bool()
    }
}

/// 返回无标题栏普通窗口的默认边框厚度与顶部实际应保留的可见边框厚度。
fn titleless_top_metrics(hwnd: HWND) -> Option<(i32, i32)> {
    unsafe {
        let ex_style = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        let mut frame = RECT::default();
        if AdjustWindowRectExForDpi(
            &mut frame,
            ESTILO_SIN_TITULO,
            false,
            ex_style,
            GetDpiForWindow(hwnd),
        )
        .is_err()
        {
            _ = AdjustWindowRectEx(&mut frame, ESTILO_SIN_TITULO, false, ex_style);
        }
        let border = -frame.left;
        let mut window_rect = RECT::default();
        if GetWindowRect(hwnd, &mut window_rect).is_err() {
            return None;
        }
        let mut visible_rect = RECT::default();
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut visible_rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
        let hidden = (visible_rect.left - window_rect.left).max(0);
        let visible = (border - hidden).max(0);
        Some((border, visible))
    }
}

/// 根据目标客户区和窗口样式计算外框矩形，含无标题栏顶部的收边补偿。
fn outer_rect_for_client(hwnd: HWND, style: WINDOW_STYLE, mut rect: RECT) -> RECT {
    unsafe {
        let ex_style = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        if AdjustWindowRectExForDpi(
            &mut rect,
            style,
            false,
            ex_style,
            GetDpiForWindow(hwnd),
        )
        .is_err()
        {
            _ = AdjustWindowRectEx(&mut rect, style, false, ex_style);
        }
        // 无标题栏时顶部只保留可见细边框，按实际厚度补偿外框，避免客户区逐次变高。
        if style.0 & WS_CAPTION.0 == 0
            && style.0 & WS_POPUP.0 == 0
            && let Some((border, visible)) = titleless_top_metrics(hwnd)
        {
            rect.top += border - visible;
        }
        rect
    }
}

/// 根据目标样式和客户区尺寸生成外框，左上角放在给定位置。
fn outer_rect_from_client_size(
    hwnd: HWND,
    style: WINDOW_STYLE,
    (width, height): (usize, usize),
    origin: (i32, i32),
) -> RECT {
    let client = RECT {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    };
    let outer = outer_rect_for_client(hwnd, style, client);
    let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
    RECT { left: origin.0, top: origin.1, right: origin.0 + w, bottom: origin.1 + h }
}

/// 顶部被收进客户区后，返回对应的边缘缩放命中结果。
fn titleless_top_hit(hwnd: HWND, punto: (i32, i32)) -> Option<LRESULT> {
    let (border, _) = titleless_top_metrics(hwnd)?;
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    if punto.1 < rect.top || punto.1 >= rect.top + border {
        return None;
    }
    if punto.0 < rect.left || punto.0 >= rect.right {
        return None;
    }
    let hit = if punto.0 < rect.left + border {
        HTTOPLEFT
    } else if punto.0 >= rect.right - border {
        HTTOPRIGHT
    } else {
        HTTOP
    };
    Some(LRESULT(hit as isize))
}

pub(crate) fn toggle_titleless(hwnd: HWND) {
    SIN_TITULO.set(!SIN_TITULO.get());
    // 全屏本身没有标题栏，切换只记录状态，回到普通窗口后生效。
    if a_pantalla_completa(hwnd) {
        return;
    }
    apply_window_style(hwnd);
}

fn apply_window_style(hwnd: HWND) {
    unsafe {
        let old_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let keep = old_style & (WS_VISIBLE.0 | WS_MAXIMIZE.0 | WS_MINIMIZE.0);
        let style = WINDOW_STYLE(window_style().0 | keep);
        let maximized = IsZoomed(hwnd).as_bool();
        let minimized = IsIconic(hwnd).as_bool();
        let client = (!maximized && !minimized).then(|| interior(hwnd));
        SetWindowLongPtrW(hwnd, GWL_STYLE, style.0 as isize);
        if let Some(client) = client {
            let outer = outer_rect_for_client(hwnd, style, client);
            let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
            _ = SetWindowPos(
                hwnd,
                None,
                outer.left,
                outer.top,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        } else {
            _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            );
        }
    }
    aplicar_fondo_titulo(
        hwnd,
        con_app(|a| a.aspecto().color).unwrap_or_else(|| preferencias::aspecto().color),
    );
    con_app(|a| a.cambiar_tamano(true));
}

pub(crate) fn alternar_pantalla_completa(hwnd: HWND) {
    let completa = a_pantalla_completa(hwnd);
    recordar_lugar(hwnd);
    if con_app(|a| a.en_bienvenida()) == Some(false) {
        preferencias::guardar_modo_ventana(completa);
    }
    unsafe {
        let pantalla = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let info = datos(pantalla);
        // Una ventana maximizada conserva ese estado: se quita para que el tamaño sea el pedido.
        if !completa && IsZoomed(hwnd).as_bool() {
            _ = ShowWindow(hwnd, SW_RESTORE);
        }
        // Vuelve a su último lugar, salvo que sea en otra pantalla.
        let lugar = preferencias::lugar().filter(alcanzable).filter(|l| {
            completa && MonitorFromRect(&l.marco, MONITOR_DEFAULTTONEAREST) == pantalla
        });
        let estilo = if !completa { ESTILO_COMPLETA } else { window_style() };
        SetWindowLongPtrW(hwnd, GWL_STYLE, (estilo | WS_VISIBLE).0 as isize);
        let r = if completa {
            if let Some(l) = lugar.filter(|l| !l.maximizada) {
                outer_rect_from_client_size(
                    hwnd,
                    estilo,
                    l.interior,
                    (l.marco.left, l.marco.top),
                )
            } else {
                lugar.map_or_else(|| centrado(&info.rcWork), |l| l.marco)
            }
        } else {
            info.rcMonitor
        };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_FRAMECHANGED);
        // 刚退出全屏时 DWM 边框信息尚未更新，先切回普通窗口，再按无标题栏的实际边框精确校准一次。
        if completa
            && estilo.0 & WS_CAPTION.0 == 0
            && estilo.0 & WS_POPUP.0 == 0
            && let Some(l) = lugar.filter(|l| !l.maximizada)
        {
            let final_rect = outer_rect_from_client_size(
                hwnd,
                estilo,
                l.interior,
                (l.marco.left, l.marco.top),
            );
            let (fw, fh) = (
                final_rect.right - final_rect.left,
                final_rect.bottom - final_rect.top,
            );
            _ = SetWindowPos(
                hwnd,
                None,
                final_rect.left,
                final_rect.top,
                fw,
                fh,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        if completa {
            // Nació sin barra de título: al agregarla, Windows no busca el icono por su cuenta.
            for (cual, lado) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
                let (cual, icono) = (WPARAM(cual as usize), LPARAM(icono(lado).0 as isize));
                SendMessageW(hwnd, WM_SETICON, Some(cual), Some(icono));
            }
        }
        if lugar.is_some_and(|l| l.maximizada) {
            _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
    aplicar_fondo_titulo(
        hwnd,
        con_app(|a| a.aspecto().color).unwrap_or_else(|| preferencias::aspecto().color),
    );
    con_app(|a| a.cambiar_tamano(true));
}

fn datos(pantalla: HMONITOR) -> MONITORINFO {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { _ = GetMonitorInfoW(pantalla, &mut info) };
    info
}

/// ¿Se puede agarrar la ventana en ese lugar? El monitor donde estaba puede ya no existir.
fn alcanzable(l: &Lugar) -> bool {
    let m = l.marco;
    let barra = RECT { left: m.left + 40, top: m.top, right: m.right - 40, bottom: m.top + 24 };
    unsafe { !MonitorFromRect(&barra, MONITOR_DEFAULTTONULL).is_invalid() }
}

/// Guarda dónde está la ventana, para la próxima vez. A pantalla completa no hay nada que guardar.
fn recordar_lugar(hwnd: HWND) {
    unsafe {
        if a_pantalla_completa(hwnd) || IsIconic(hwnd).as_bool() {
            return;
        }
        let maximizada = IsZoomed(hwnd).as_bool();
        let mut marco = RECT::default();
        if maximizada {
            let mut p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut p).is_err() {
                return;
            }
            // Viene contado desde el área de trabajo, no desde la pantalla.
            let info = datos(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST));
            let dx = info.rcWork.left - info.rcMonitor.left;
            let dy = info.rcWork.top - info.rcMonitor.top;
            let n = p.rcNormalPosition;
            marco = RECT {
                left: n.left + dx,
                top: n.top + dy,
                right: n.right + dx,
                bottom: n.bottom + dy,
            };
        } else if GetWindowRect(hwnd, &mut marco).is_err() {
            return;
        }
        preferencias::guardar_lugar(&Lugar { marco, maximizada, interior: tamano(hwnd) });
    }
}

/// Ya es un arrastre y no un clic con el pulso flojo.
fn se_alejo(antes: (i32, i32), ahora: (i32, i32)) -> bool {
    let (dx, dy) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
    (ahora.0 - antes.0).abs() >= dx || (ahora.1 - antes.1).abs() >= dy
}

fn hace_menos(desde: Option<Instant>, tiempo: Duration) -> bool {
    desde.is_some_and(|t| t.elapsed() < tiempo)
}

/// Cuando el ratón se aleja lo suficiente, Windows sigue como si se tomara la barra de título.
fn llevar_ventana(hwnd: HWND, antes: (i32, i32), ahora: (i32, i32), botones: WPARAM) {
    const BOTON_IZQUIERDO: usize = 1; // MK_LBUTTON
    unsafe {
        if botones.0 & BOTON_IZQUIERDO == 0 {
            return ARRASTRE.set(None); // se soltó fuera de la ventana
        }
        if se_alejo(antes, ahora) {
            ARRASTRE.set(None);
            let mut p = POINT { x: antes.0, y: antes.1 };
            _ = ClientToScreen(hwnd, &mut p);
            let donde = LPARAM(((p.y as u16 as isize) << 16) | p.x as u16 as isize);
            _ = ReleaseCapture();
            SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(donde));
        }
    }
}

fn cambiar_idioma(i: Idioma) {
    idioma::aplicar(i);
    con_app(|a| a.cambiar_idioma());
}

/// `punto` está en coordenadas de pantalla, o es (-1, -1) si se pidió con el teclado.
pub(crate) fn abrir_menu(hwnd: HWND, punto: (i32, i32)) -> Option<()> {
    let r = interior(hwnd);
    let mut p = POINT { x: punto.0, y: punto.1 };
    if punto == (-1, -1) {
        p = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
    } else if p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom {
        return None; // la barra de título tiene su propio menú
    }
    let (
        aspecto,
        hay_foto,
        alpha_mode,
        repite,
        loop_gallery,
        sort_mode,
        sort_reverse,
        info_panel,
        title_full_path,
        has_config_errors,
        config_errors_visible,
        is_zip,
        zip_whole_archive,
    ) = con_app(|a| {
        (
            a.aspecto(),
            !a.en_bienvenida(),
            a.alpha_mode(),
            a.repite(),
            a.loop_gallery(),
            a.sort_mode(),
            a.sort_reverse(),
            a.info_visible(),
            a.title_full_path(),
            a.has_config_errors(),
            a.config_errors_visible(),
            a.zip_mode().is_some(),
            a.zip_mode() == Some(true),
        )
    })?;
    let estado = menu::Estado {
        hay_foto,
        is_zip,
        zip_whole_archive,
        completa: a_pantalla_completa(hwnd),
        repite,
        loop_gallery,
        sort_mode,
        sort_reverse,
        info_panel,
        title_full_path,
        prepare_first_photo: preferencias::prepare_first_photo(),
        has_config_errors,
        config_errors_visible,
        aspecto,
        alpha_mode,
        idioma: idioma::elegida(),
    };
    let cambiar = |nuevo: Aspecto| con_app(|a| a.cambiar_aspecto(nuevo));
    match menu::elegir(hwnd, p, &estado) {
        Some(Accion::AlternarVentana) => alternar_pantalla_completa(hwnd),
        Some(Accion::AbrirOtra) => elegir(hwnd),
        Some(Accion::Girar) => _ = con_app(App::girar),
        Some(Accion::Repetir) => _ = con_app(App::alternar_repeticion),
        Some(Accion::LoopGallery) => _ = con_app(App::toggle_gallery_loop),
        Some(Accion::ZipScope) => _ = con_app(App::toggle_zip_scope),
        Some(Accion::SortMode(mode)) => _ = con_app(|a| a.set_sort_mode(mode)),
        Some(Accion::SortReverse) => _ = con_app(App::toggle_sort_reverse),
        Some(Accion::InfoPanel) => _ = con_app(App::toggle_info_panel),
        Some(Accion::TitleFullPath) => _ = con_app(App::toggle_title_full_path),
        Some(Accion::TogglePrepareFirstPhoto) => _ = con_app(App::toggle_prepare_first_photo),
        Some(Accion::ErroresConfig) => _ = con_app(App::toggle_config_errors_panel),
        Some(Accion::Transparencia(transparencia)) => {
            _ = cambiar(Aspecto { transparencia, ..aspecto });
        }
        Some(Accion::Color(color)) => _ = cambiar(Aspecto { color, ..aspecto }),
        Some(Accion::OtroColor) => {
            if let Some(color) = dinamico::elegir_color(hwnd, aspecto.color) {
                cambiar(Aspecto { color, ..aspecto });
            }
        }
        Some(Accion::AlphaMode(mode)) => _ = con_app(|a| a.cambiar_alpha_mode(mode)),
        Some(Accion::Idioma(i)) => cambiar_idioma(i),
        Some(Accion::OpenConfig) => {
            intentar_abrir(hwnd, preferencias::archivo_para_editar(), textos().sin_configuracion);
        }
        Some(Accion::OpenInputConfig) => {
            intentar_abrir(hwnd, keymap::archivo_para_editar(), textos().sin_configuracion);
        }
        Some(Accion::OpenConfigDir) => {
            intentar_abrir(hwnd, preferencias::directorio_para_abrir(), textos().sin_configuracion);
        }
        Some(Accion::OpenConfigDocs) => {
            let ruta = preferencias::generar_documentacion_configuracion().ok();
            intentar_abrir(hwnd, ruta, textos().config_docs_failed);
        }
        Some(Accion::Cerrar) => destruir(hwnd),
        // Se conecta el navegador, y solo si se pide: Zas nunca usa la red.
        Some(Accion::VerSiHayNueva) => {
            abrir_en_navegador(hwnd, textos().pagina_version);
        }
        Some(Accion::OpenRepository) => {
            abrir_en_navegador(hwnd, textos().repository_url);
        }
        None => MENU_CERRADO.set(Some(Instant::now())),
    }
    Some(())
}

// --- Utilidades para App -----------------------------------------------------------------------

/// 窗口内容已经展示后恢复系统窗口过渡动画（最大化、还原等）。
pub fn permitir_transiciones(hwnd: HWND) {
    _ = dinamico::atributo_de_dwm(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, false);
}

pub fn tamano(hwnd: HWND) -> (usize, usize) {
    let mut r = RECT::default();
    unsafe { _ = GetClientRect(hwnd, &mut r) };
    (r.right as usize, r.bottom as usize)
}

pub fn densidad(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0
}

pub fn mostrar(hwnd: HWND) {
    mostrar_con(hwnd, SW_SHOW);
    activar(hwnd);
}

/// Antes de iniciar el vuelo, deja visible la ventana y difiere la activación
/// hasta haber enviado el primer cuadro. La maximizada mantiene el trato habitual.
pub fn mostrar_para_efecto(hwnd: HWND) {
    mostrar_con(hwnd, SW_SHOWNA);
}

fn mostrar_con(hwnd: HWND, normal: SHOW_WINDOW_CMD) {
    unsafe {
        // El Explorador pide «normal» para la primera ventana, y eso desharía la maximizada.
        let como = if IsZoomed(hwnd).as_bool() { SW_SHOWMAXIMIZED } else { normal };
        _ = ShowWindow(hwnd, como);
    }
    programar_acrilico_titulo(hwnd);
}

/// 窗口显示后延迟启用标题栏亚克力，让图片先出现在第一帧。
fn programar_acrilico_titulo(hwnd: HWND) {
    if preferencias::titlebar_acrylic() && !ACRILICO_LISTO.load(Ordering::Relaxed) {
        unsafe { _ = SetTimer(Some(hwnd), T_ACRILICO, 10, None) };
    }
}

pub fn activar(hwnd: HWND) {
    unsafe { _ = SetForegroundWindow(hwnd) };
}

/// La muestra sin que se vea, para pintarla con tiempo. `false`: no se puede, y sigue oculta.
pub fn mostrar_tapada(hwnd: HWND) -> bool {
    let puede = tapar(hwnd, true);
    if puede {
        // Sin activarla: Windows no toma en cuenta una ventana tapada para esconder la barra de
        // tareas, y después no lo revisa.
        unsafe { _ = ShowWindow(hwnd, SW_SHOWNA) };
    }
    puede
}

/// Lo que haya pintado aparece de una vez.
pub fn destapar(hwnd: HWND) {
    unsafe { _ = ValidateRect(Some(hwnd), None) };
    marcar("validada");
    tapar(hwnd, false);
    marcar("destapada");
    programar_acrilico_titulo(hwnd);
    unsafe { _ = SetForegroundWindow(hwnd) };
}

/// 单实例转发请求到达时，把已有窗口从最小化恢复并带到前台。
fn traer_al_frente(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            _ = ShowWindow(hwnd, SW_RESTORE);
        }
        _ = SetForegroundWindow(hwnd);
    }
}

/// 处理启动早期暂存的单实例打开请求。
fn atender_pendiente(hwnd: HWND) {
    let pendiente = PENDING_OPEN.with_borrow_mut(|p| p.take());
    if let Some((ruta, archive_scope)) = pendiente {
        if abrir_y_aplicar(hwnd, ruta.clone(), archive_scope).is_none() {
            PENDING_OPEN.with_borrow_mut(|p| *p = Some((ruta, archive_scope)));
            PENDING_FOCUS.set(true);
            return;
        }
        PENDING_FOCUS.set(false);
        traer_al_frente(hwnd);
    } else if PENDING_FOCUS.take() {
        traer_al_frente(hwnd);
    }
}

fn tapar(hwnd: HWND, si: bool) -> bool {
    dinamico::atributo_de_dwm(hwnd, DWMWA_CLOAK, si).is_ok()
}

pub fn repintar(hwnd: HWND) {
    unsafe { _ = InvalidateRect(Some(hwnd), None, false) };
}

/// Pide un cuadro nuevo sin dar por perdido lo que ya hay en la ventana.
pub fn repintar_sin_borrar(hwnd: HWND) {
    unsafe { _ = RedrawWindow(Some(hwnd), None, None, RDW_INTERNALPAINT) };
}

/// Dispara una sola vez; volver a llamarlo reinicia la cuenta.
pub fn temporizar(hwnd: HWND, cual: usize, en: Duration) {
    unsafe { SetTimer(Some(hwnd), cual, en.as_millis() as u32, None) };
}

fn intentar_abrir(hwnd: HWND, ruta: Option<std::path::PathBuf>, error: &'static str) {
    let abierto = ruta
        .ok_or(())
        .and_then(|ruta| dinamico::abrir_archivo(hwnd, &ruta).map_err(|_| ()));
    if abierto.is_err() {
        con_app(|a| {
            a.rotular(error.into());
            a.pintar();
        });
    }
}

fn abrir_en_navegador(hwnd: HWND, url: &str) {
    if dinamico::abrir_en_navegador(hwnd, url).is_err() {
        con_app(|a| {
            a.rotular(textos().sin_navegador.into());
            a.pintar();
        });
    }
}

pub fn titular(hwnd: HWND, source: &ImageSource, full_path: bool) {
    let nombre = source.display_path(full_path, preferencias::show_parent_folder());
    let titulo = if preferencias::show_title_app_name() {
        format!("{nombre} - Zas")
    } else {
        nombre
    };
    unsafe { _ = SetWindowTextW(hwnd, &HSTRING::from(titulo)) };
}

/// Respeta «Efectos de animación» de la configuración de Windows.
pub fn con_animaciones() -> bool {
    let mut si = BOOL::from(true);
    unsafe {
        let valor = Some((&raw mut si).cast());
        _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, valor, Default::default());
    }
    si.as_bool()
}

/// Mensaje para DebugView; no se guarda en ningún lado.
pub fn registrar(texto: &str) {
    unsafe { OutputDebugStringW(&HSTRING::from(format!("Zas: {texto}\n"))) };
}

pub fn esperar_composicion() {
    _ = dinamico::esperar_a_dwm();
}

pub fn terminar() {
    unsafe { PostQuitMessage(0) };
}



