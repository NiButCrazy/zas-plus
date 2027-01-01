//! Menú del clic derecho: lo poco que se puede elegir en Zas, sin ventana de opciones.

use crate::idioma::{self, Idioma, textos};
use crate::keymap::{self, Action as KeyAction};
use crate::menu_theme;
use crate::preferencias::Aspecto;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};
use zas_nucleo::marca::TINTA;
use zas_nucleo::{AlphaMode, SortMode};

#[derive(Clone, Copy)]
pub enum Accion {
    AlternarVentana,
    AbrirOtra,
    Girar,
    Repetir,
    LoopGallery,
    ZipScope,
    SortMode(SortMode),
    SortReverse,
    InfoPanel,
    TitleFullPath,
    TogglePrepareFirstPhoto,
    Transparencia(u8),
    Color([u8; 3]),
    OtroColor,
    AlphaMode(AlphaMode),
    Idioma(Idioma),
    OpenConfig,
    OpenInputConfig,
    OpenConfigDir,
    OpenConfigDocs,
    ErroresConfig,
    Cerrar,
    VerSiHayNueva,
    OpenRepository,
}

/// Lo que hoy está elegido.
pub struct Estado {
    pub hay_foto: bool,
    pub completa: bool,
    /// 当前动画是否重复播放；非动画图片为 None。
    pub repite: Option<bool>,
    /// 当前会话是否循环查看图片列表。
    pub loop_gallery: bool,
    /// 当前图片是否来自 ZIP 压缩包。
    pub is_zip: bool,
    /// 压缩包图库是否处于整包浏览范围。
    pub zip_whole_archive: bool,
    /// 当前会话使用的图片排序方式。
    pub sort_mode: SortMode,
    /// 当前会话是否倒序显示图片列表。
    pub sort_reverse: bool,
    /// 图片信息面板是否显示。
    pub info_panel: bool,
    /// 标题栏是否显示完整路径。
    pub title_full_path: bool,
    /// 是否已启用“准备第一张照片”计划任务。
    pub prepare_first_photo: bool,
    /// 是否存在配置或快捷键错误。
    pub has_config_errors: bool,
    /// 配置错误面板是否显示。
    pub config_errors_visible: bool,
    pub aspecto: Aspecto,
    pub alpha_mode: AlphaMode,
    pub idioma: Idioma,
}

// En el mismo orden que sus nombres en `Textos`.
const TRANSPARENCIAS: [u8; 5] = [0, 20, 40, 60, 80];
const COLORES: [[u8; 3]; 4] = [TINTA, [0; 3], [0x80; 3], [0xFF; 3]];
const ALPHA_MODES: [AlphaMode; 5] = [
    AlphaMode::Checkerboard,
    AlphaMode::White,
    AlphaMode::Black,
    AlphaMode::IgnoreAlpha,
    AlphaMode::BackgroundColor,
];

/// Atiende mensajes hasta que se elige algo, así que debe llamarse con `App` libre.
pub fn elegir(hwnd: HWND, donde: POINT, e: &Estado) -> Option<Accion> {
    menu_theme::apply_for_menu();
    let mut acciones = Vec::new();
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        // Destruir el principal destruye también los submenús ya colgados.
        let elegido = armar(menu, e, &mut acciones).map(|()| {
            let opciones = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            TrackPopupMenu(menu, opciones, donde.x, donde.y, None, hwnd, None).0 as usize
        });
        _ = DestroyMenu(menu);
        acciones.get(elegido.ok()?.checked_sub(1)?).copied()
    }
}

/// El número de cada renglón es su lugar en `acciones`, contando desde 1.
fn armar(menu: HMENU, e: &Estado, acciones: &mut Vec<Accion>) -> Result<()> {
    let mut renglon = |m: HMENU, texto: &str, marcado: bool, a: Accion| {
        acciones.push(a);
        let marca = if marcado { MF_CHECKED } else { MF_UNCHECKED };
        unsafe { AppendMenuW(m, MF_STRING | marca, acciones.len(), &HSTRING::from(texto)) }
    };
    let info = |m: HMENU, texto: &str| unsafe {
        AppendMenuW(
            m,
            MF_STRING | MF_DISABLED | MF_GRAYED,
            0,
            &HSTRING::from(texto),
        )
    };
    let submenu = |texto: &str| unsafe {
        let s = CreatePopupMenu()?;
        AppendMenuW(menu, MF_POPUP, s.0 as usize, &HSTRING::from(texto)).map(|()| s)
    };
    let separate_in = |m: HMENU| unsafe { AppendMenuW(m, MF_SEPARATOR, 0, w!("")) };
    let separar = || separate_in(menu);

    let t = textos();
    // 快捷键提示跟随 input.toml 当前实际生效的绑定；没有绑定则不显示。
    let etiqueta = |texto: &str, accion: KeyAction| match keymap::shortcut_label(&accion) {
        Some(atajo) => format!("{texto}\t{atajo}"),
        None => texto.to_string(),
    };
    let modo = if e.completa { t.ver_en_ventana } else { t.ver_completa };
    renglon(
        menu,
        &etiqueta(modo, KeyAction::Fullscreen),
        false,
        Accion::AlternarVentana,
    )?;
    renglon(
        menu,
        &etiqueta(t.abrir_otra, KeyAction::Open),
        false,
        Accion::AbrirOtra,
    )?;
    if e.hay_foto {
        renglon(menu, &etiqueta(t.girar, KeyAction::Rotate), false, Accion::Girar)?;
    }
    if let Some(si) = e.repite {
        renglon(menu, t.repetir, si, Accion::Repetir)?;
    }
    if e.hay_foto {
        renglon(menu, t.loop_gallery, e.loop_gallery, Accion::LoopGallery)?;
        if e.is_zip {
            renglon(
                menu,
                t.zip_whole_archive,
                e.zip_whole_archive,
                Accion::ZipScope,
            )?;
        }
        let s = submenu(t.sort_mode)?;
        for (label, mode) in [
            (t.sort_default, SortMode::Default),
            (t.sort_size, SortMode::Size),
            (t.sort_modified, SortMode::Modified),
            (t.sort_explorer, SortMode::Explorer),
        ] {
            renglon(s, label, e.sort_mode == mode, Accion::SortMode(mode))?;
        }
        separate_in(s)?;
        renglon(s, t.sort_reverse, e.sort_reverse, Accion::SortReverse)?;
        renglon(
            menu,
            &etiqueta(t.info_panel, KeyAction::ToggleInfo),
            e.info_panel,
            Accion::InfoPanel,
        )?;
        renglon(
            menu,
            &etiqueta(t.title_full_path, KeyAction::ToggleTitleFullPath),
            e.title_full_path,
            Accion::TitleFullPath,
        )?;
    }
    separar()?;
    let s = submenu(t.transparencia)?;
    for (texto, n) in t.transparencias.into_iter().zip(TRANSPARENCIAS) {
        renglon(s, texto, e.aspecto.transparencia == n, Accion::Transparencia(n))?;
    }
    let s = submenu(t.color)?;
    for (texto, c) in t.colores.into_iter().zip(COLORES) {
        renglon(s, texto, e.aspecto.color == c, Accion::Color(c))?;
    }
    let propio = !COLORES.contains(&e.aspecto.color);
    renglon(s, t.otro_color, propio, Accion::OtroColor)?;
    let s = submenu(t.alpha_background)?;
    for (texto, mode) in t.alpha_backgrounds.into_iter().zip(ALPHA_MODES) {
        renglon(s, texto, e.alpha_mode == mode, Accion::AlphaMode(mode))?;
    }
    let s = submenu(t.idioma)?;
    for i in Idioma::OPCIONES {
        renglon(s, idioma::nombre(i), e.idioma == i, Accion::Idioma(i))?;
    }
    let s = submenu(t.configuracion)?;
    renglon(s, t.config_app, false, Accion::OpenConfig)?;
    renglon(s, t.config_shortcuts, false, Accion::OpenInputConfig)?;
    renglon(s, t.config_dir, false, Accion::OpenConfigDir)?;
    renglon(s, t.config_docs, false, Accion::OpenConfigDocs)?;
    let s = submenu(t.system)?;
    renglon(
        s,
        t.prepare_first_photo,
        e.prepare_first_photo,
        Accion::TogglePrepareFirstPhoto,
    )?;
    let s = submenu(t.about)?;
    renglon(s, t.ver_si_hay_nueva, false, Accion::VerSiHayNueva)?;
    renglon(s, t.repository, false, Accion::OpenRepository)?;
    info(s, &format!("Zas Plus {}", env!("CARGO_PKG_VERSION")))?;
    info(s, &format!("{} {}", t.author, "NiButCrazy"))?;
    if e.has_config_errors {
        renglon(menu, t.config_errors_menu, e.config_errors_visible, Accion::ErroresConfig)?;
    }
    separar()?;
    renglon(menu, &etiqueta(t.cerrar, KeyAction::Quit), false, Accion::Cerrar)
}

