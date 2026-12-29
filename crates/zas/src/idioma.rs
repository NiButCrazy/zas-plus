//! Todos los textos que ve la gente, en cada idioma disponible.

use crate::preferencias;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use zas_nucleo::{Error, Formato};

/// Lo elegido en el menú. El valor numérico es el que se guarda en el registro.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Idioma {
    /// El de Windows: si no hay traducción para ese idioma, inglés.
    Automatico = 0,
    Espanol = 1,
    Ingles = 2,
    ChinoSimplificado = 3,
}

impl Idioma {
    /// Opciones del menú, en el orden en que se muestran.
    pub const OPCIONES: [Idioma; 4] =
        [Idioma::Automatico, Idioma::Espanol, Idioma::Ingles, Idioma::ChinoSimplificado];

    pub fn desde_valor(valor: u32) -> Idioma {
        Self::OPCIONES.into_iter().find(|i| *i as u32 == valor).unwrap_or(Idioma::Automatico)
    }

    fn lengua(self) -> Option<&'static Lengua> {
        LENGUAS.iter().find(|l| l.idioma == self)
    }
}

/// Los datos que cambian de un idioma a otro. Añadir uno es sumar su `Textos` y una fila en
/// `LENGUAS`: el resto del programa no necesita saber nada más.
struct Lengua {
    idioma: Idioma,
    /// Nombre en su propia lengua: así lo encuentra quien no entiende la actual.
    nombre: &'static str,
    /// Identificador primario del idioma de interfaz de Windows (bits bajos de LANGID).
    windows: u16,
    textos: &'static Textos,
    /// Familia y configuración regional para DirectWrite.
    fuente: &'static str,
    locale: &'static str,
}

pub struct Textos {
    pub invitacion: &'static str,
    pub aviso_menu: &'static str,
    pub sin_guardar: &'static str,
    pub sin_translucido: &'static str,
    pub efecto_si: &'static str,
    pub efecto_no: &'static str,
    pub abriran_como_ultima: &'static str,
    pub abriran_completas: &'static str,
    pub abriran_en_ventana: &'static str,
    pub sin_ventana: &'static str,

    pub ver_en_ventana: &'static str,
    pub ver_completa: &'static str,
    pub abrir_otra: &'static str,
    pub girar: &'static str,
    pub transparencia: &'static str,
    pub transparencias: [&'static str; 5],
    pub color: &'static str,
    pub colores: [&'static str; 4],
    pub otro_color: &'static str,
    pub al_abrir: &'static str,
    pub modos: [&'static str; 3],
    pub efecto: &'static str,
    pub idioma: &'static str,
    pub idioma_automatico: &'static str,
    pub cerrar: &'static str,
    pub ver_si_hay_nueva: &'static str,
    /// La versión va después del «#»: el navegador no se la manda a nadie.
    pub pagina_version: &'static str,
    pub sin_navegador: &'static str,

    pub filtro_imagenes: &'static str,
    pub filtro_todos: &'static str,

    no_se_pudo_abrir: &'static str,
    no_esta: &'static str,
    sin_permiso: &'static str,
    danada: &'static str,
    muy_grande: &'static str,
    falta_heic: &'static str,
    falta_avif: &'static str,
    por_ciento: &'static str,
}

static ESPANOL: Textos = Textos {
    invitacion: "Soltá una imagen acá, o hacé clic para elegirla",
    aviso_menu: "Clic derecho: ventana, fondo y más opciones",
    sin_guardar: "No se pudo guardar la preferencia",
    sin_translucido: "Esta PC no admite el fondo traslúcido",
    efecto_si: "Efecto de apertura: activado",
    efecto_no: "Efecto de apertura: desactivado",
    abriran_como_ultima: "Las fotos se abrirán como la última vez",
    abriran_completas: "Las fotos se abrirán a pantalla completa",
    abriran_en_ventana: "Las fotos se abrirán en ventana",
    sin_ventana: "Zas no pudo abrir su ventana.",

    ver_en_ventana: "Ver en ventana\tF",
    ver_completa: "Ver a pantalla completa\tF",
    abrir_otra: "Abrir otra imagen…\tCtrl+O",
    girar: "Girar\tR",
    transparencia: "Transparencia del fondo",
    transparencias: ["Ninguna", "Poca (20 %)", "Media (40 %)", "Mucha (60 %)", "Máxima (80 %)"],
    color: "Color del fondo",
    colores: ["Tinta de Zas", "Negro", "Gris", "Blanco"],
    otro_color: "Otro color…",
    al_abrir: "Al abrir una foto",
    modos: ["Como la última vez", "Siempre a pantalla completa", "Siempre en ventana"],
    efecto: "Efecto de apertura\tE",
    idioma: "Idioma (Language)",
    idioma_automatico: "El de Windows",
    cerrar: "Cerrar\tEsc",
    ver_si_hay_nueva: "Ver si hay una nueva",
    pagina_version: concat!("https://zas.centeran.com/es/version/#", env!("CARGO_PKG_VERSION")),
    sin_navegador: "No se pudo abrir el navegador",

    filtro_imagenes: "Imágenes",
    filtro_todos: "Todos los archivos",

    no_se_pudo_abrir: "No se pudo abrir",
    no_esta: "el archivo ya no está",
    sin_permiso: "no hay permiso para leer el archivo",
    danada: "el archivo está dañado o no es una imagen compatible",
    muy_grande: "la imagen es demasiado grande",
    falta_heic: "a Windows le falta un complemento\n\
        Instalá «HEIF Image Extension» y «HEVC Video Extensions» desde Microsoft Store",
    falta_avif: "a Windows le falta un complemento\n\
        Instalá «HEIF Image Extension» y «AV1 Video Extension» desde Microsoft Store",
    por_ciento: " %",
};

static INGLES: Textos = Textos {
    invitacion: "Drop an image here, or click to choose one",
    aviso_menu: "Right-click for window, background and more options",
    sin_guardar: "Your preference could not be saved",
    sin_translucido: "This PC does not support the translucent background",
    efecto_si: "Opening effect: on",
    efecto_no: "Opening effect: off",
    abriran_como_ultima: "Photos will open the way you last used",
    abriran_completas: "Photos will open in full screen",
    abriran_en_ventana: "Photos will open in a window",
    sin_ventana: "Zas could not open its window.",

    ver_en_ventana: "View in a window\tF",
    ver_completa: "View full screen\tF",
    abrir_otra: "Open another image…\tCtrl+O",
    girar: "Rotate\tR",
    transparencia: "Background transparency",
    transparencias: ["None", "Low (20%)", "Medium (40%)", "High (60%)", "Maximum (80%)"],
    color: "Background color",
    colores: ["Zas ink", "Black", "Gray", "White"],
    otro_color: "Other color…",
    al_abrir: "When opening a photo",
    modos: ["Same as last time", "Always full screen", "Always in a window"],
    efecto: "Opening effect\tE",
    idioma: "Language (Idioma)",
    idioma_automatico: "Same as Windows",
    cerrar: "Close\tEsc",
    ver_si_hay_nueva: "Check for a newer one",
    pagina_version: concat!("https://zas.centeran.com/version/#", env!("CARGO_PKG_VERSION")),
    sin_navegador: "Could not open the browser",

    filtro_imagenes: "Images",
    filtro_todos: "All files",

    no_se_pudo_abrir: "Could not open",
    no_esta: "the file is no longer there",
    sin_permiso: "you don't have permission to read the file",
    danada: "the file is damaged or is not a supported image",
    muy_grande: "the image is too large",
    falta_heic: "Windows is missing an add-on\n\
        Install “HEIF Image Extension” and “HEVC Video Extensions” from the Microsoft Store",
    falta_avif: "Windows is missing an add-on\n\
        Install “HEIF Image Extension” and “AV1 Video Extension” from the Microsoft Store",
    por_ciento: "%",
};

static ZHCN: Textos = Textos {
    invitacion: "将图片拖到此处，或点击选择一张",
    aviso_menu: "右键点击可设置窗口、背景等更多选项",
    sin_guardar: "无法保存您的偏好设置",
    sin_translucido: "此电脑不支持半透明背景",
    efecto_si: "打开效果：开",
    efecto_no: "打开效果：关",
    abriran_como_ultima: "照片将按照您上次使用的方式打开",
    abriran_completas: "照片将以全屏方式打开",
    abriran_en_ventana: "照片将在窗口中打开",
    sin_ventana: "Zas 无法打开其窗口。",

    ver_en_ventana: "在窗口中查看\tF",
    ver_completa: "全屏查看\tF",
    abrir_otra: "打开另一张图片…\tCtrl+O",
    girar: "旋转\tR",
    transparencia: "背景透明度",
    transparencias: ["无", "低 (20%)", "中 (40%)", "高 (60%)", "最高 (80%)"],
    color: "背景颜色",
    colores: ["Zas 墨色", "黑色", "灰色", "白色"],
    otro_color: "其他颜色…",
    al_abrir: "打开照片时",
    modos: ["与上次相同", "始终全屏", "始终在窗口中"],
    efecto: "打开效果\tE",
    idioma: "语言",
    idioma_automatico: "与 Windows 相同",
    cerrar: "关闭\tEsc",
    ver_si_hay_nueva: "检查是否有新版本",
    pagina_version: concat!("https://zas.centeran.com/version/#", env!("CARGO_PKG_VERSION")),
    sin_navegador: "无法打开浏览器",

    filtro_imagenes: "图片",
    filtro_todos: "所有文件",

    no_se_pudo_abrir: "无法打开",
    no_esta: "文件已不存在",
    sin_permiso: "您没有读取该文件的权限",
    danada: "文件已损坏或不是支持的图片格式",
    muy_grande: "图片太大",
    falta_heic: "Windows 缺少必要的组件\n\
        请从 Microsoft Store 安装“HEIF 图像扩展”和“HEVC 视频扩展”",
    falta_avif: "Windows 缺少必要的组件\n\
        请从 Microsoft Store 安装“HEIF 图像扩展”和“AV1 视频扩展”",
    por_ciento: "%",
};

/// Las lenguas de verdad, sin `Automatico`. La primera que coincide con el idioma de Windows se
/// usa en modo automático; si ninguna coincide, se cae en inglés.
const LENGUAS: [Lengua; 3] = [
    Lengua {
        idioma: Idioma::Espanol,
        nombre: "Español",
        windows: 0x0A,
        textos: &ESPANOL,
        fuente: "Segoe UI",
        locale: "es",
    },
    Lengua {
        idioma: Idioma::Ingles,
        nombre: "English",
        windows: 0x09,
        textos: &INGLES,
        fuente: "Segoe UI",
        locale: "en",
    },
    Lengua {
        idioma: Idioma::ChinoSimplificado,
        nombre: "简体中文",
        windows: 0x04,
        textos: &ZHCN,
        fuente: "Microsoft YaHei UI",
        locale: "zh-CN",
    },
];

/// Posición de la lengua por defecto cuando Windows usa un idioma que Zas no traduce.
const POR_DEFECTO: usize = 1;

/// 0: todavía sin aplicar; 1..=LENGUAS.len(): posición en `LENGUAS` más uno.
/// Así nadie paga por averiguar el idioma hasta que hace falta un texto.
static ACTIVA: AtomicU8 = AtomicU8::new(0);

fn activa() -> &'static Lengua {
    let i = ACTIVA.load(Ordering::Relaxed);
    if i == 0 {
        aplicar(preferencias::idioma());
        return activa();
    }
    &LENGUAS[i as usize - 1]
}

fn resolver(i: Idioma) -> &'static Lengua {
    const PRINCIPAL: u16 = 0x3FF; // el resto de los bits es la variante regional
    let buscada = match i {
        Idioma::Automatico => {
            let windows = unsafe { GetUserDefaultUILanguage() & PRINCIPAL };
            LENGUAS.iter().find(|l| l.windows == windows)
        }
        otra => otra.lengua(),
    };
    buscada.unwrap_or(&LENGUAS[POR_DEFECTO])
}

pub fn textos() -> &'static Textos {
    activa().textos
}

/// Familia y configuración regional que necesita el pintor para el texto del idioma actual.
pub fn tipografia() -> (&'static str, &'static str) {
    let l = activa();
    (l.fuente, l.locale)
}

/// Nombre de una opción del menú. El automático se muestra en el idioma actual; cada lengua, en
/// la suya.
pub fn nombre(i: Idioma) -> &'static str {
    match i {
        Idioma::Automatico => textos().idioma_automatico,
        otra => otra.lengua().map_or("", |l| l.nombre),
    }
}

pub fn aplicar(i: Idioma) {
    let elegida = resolver(i);
    let pos = LENGUAS.iter().position(|l| l.idioma == elegida.idioma).unwrap_or(POR_DEFECTO);
    ACTIVA.store(pos as u8 + 1, Ordering::Relaxed);
}

pub fn porcentaje(fraccion: f64) -> String {
    format!("{:.0}{}", fraccion * 100.0, textos().por_ciento)
}

pub fn no_se_pudo_abrir(ruta: &Path, e: &Error) -> String {
    let t = textos();
    let nombre = ruta.file_name().unwrap_or(ruta.as_os_str()).to_string_lossy();
    let motivo = match e {
        Error::NoEsta => t.no_esta.into(),
        Error::SinPermiso => t.sin_permiso.into(),
        Error::Danada => t.danada.into(),
        Error::MuyGrande(w, h) => format!("{} ({w}×{h})", t.muy_grande),
        Error::FaltaCodec(Formato::Heic) => t.falta_heic.into(),
        Error::FaltaCodec(Formato::Avif) => t.falta_avif.into(),
        // Lo que diga Windows, que ya viene en el idioma de Windows.
        Error::Lectura(e) => e.clone(),
        Error::Cancelada => String::new(),
    };
    format!("{} {nombre}: {motivo}", t.no_se_pudo_abrir)
}
