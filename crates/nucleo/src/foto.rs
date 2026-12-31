use crate::animacion::{paleta_cortada, puede_moverse};
use crate::color::{Perfil, heif_cortado, icc_de_jpeg};
use crate::jpeg::{self, Factores};
use crate::permiso::{Lector, MAX_PIXELES, siempre, validar_dimensiones};
use crate::{Mapa, Orientacion, Paso, Permiso, encajar, reducir, reservar};
use image::{ColorType, DynamicImage, ImageDecoder, ImageReader, Limits, RgbaImage};
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

mod svg;
pub(crate) use svg::{Animado, PILA_LARGA};
mod webp;

/// Por qué no se pudo abrir una foto. El texto lo pone cada interfaz, en su idioma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    NoEsta,
    SinPermiso,
    Danada,
    MuyGrande(usize, usize),
    /// Windows sabe abrirlo, pero le falta instalar el decodificador.
    FaltaCodec(Formato),
    /// Otro problema al leer el archivo, tal como lo cuenta el sistema.
    Lectura(String),
    /// Dejó de hacer falta antes de terminar. Nadie llega a verlo.
    Cancelada,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    Heic,
    Avif,
}

/// 32 位图像透明区域的显示模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaMode {
    /// 棋盘格
    Checkerboard,
    /// 白色背景
    White,
    /// 黑色背景
    Black,
    /// 忽略 alpha 通道，直接显示 RGB
    IgnoreAlpha,
    /// 使用当前窗口背景颜色
    BackgroundColor,
}

/// 透明区域合成参数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlphaBackground {
    pub mode: AlphaMode,
    pub color: [u8; 3],
}

impl Default for AlphaBackground {
    fn default() -> Self {
        Self { mode: AlphaMode::Checkerboard, color: [0; 3] }
    }
}

impl AlphaBackground {
    pub const fn new(mode: AlphaMode, color: [u8; 3]) -> Self {
        Self { mode, color }
    }

    /// 兼容旧的纯色背景调用。
    pub const fn solid(color: [u8; 3]) -> Self {
        Self { mode: AlphaMode::BackgroundColor, color }
    }

    /// 纯色背景颜色；棋盘格模式不在此处使用。
    pub(super) fn solid_color(self) -> [u8; 3] {
        match self.mode {
            AlphaMode::White => [255; 3],
            AlphaMode::Black => [0; 3],
            AlphaMode::BackgroundColor => self.color,
            AlphaMode::Checkerboard | AlphaMode::IgnoreAlpha => [0; 3],
        }
    }
}

/// 棋盘格单个格子的视口边长（像素）。
const CHECKER_CELL: i64 = 15;
const CHECKER_LIGHT: [u8; 3] = [255; 3];
const CHECKER_DARK: [u8; 3] = [204; 3];

/// 按视口坐标计算棋盘格颜色，供回退渲染和开屏动画使用。
fn checker_color(x: i64, y: i64) -> [u8; 3] {
    let cell_x = x.div_euclid(CHECKER_CELL);
    let cell_y = y.div_euclid(CHECKER_CELL);
    if (cell_x + cell_y).rem_euclid(2) == 0 { CHECKER_LIGHT } else { CHECKER_DARK }
}

impl Formato {
    /// Las marcas al comienzo del archivo dicen qué hay adentro.
    fn leer(datos: &[u8]) -> Option<Self> {
        let largo = u32::from_be_bytes(datos.get(..4)?.try_into().ok()?) as usize;
        if datos.get(4..8)? != b"ftyp" {
            return None;
        }
        let marcas = datos.get(8..largo.clamp(8, 256).min(datos.len()))?;
        let tiene = |m: &[&[u8; 4]]| marcas.as_chunks::<4>().0.iter().any(|x| m.contains(&x));
        if tiene(&[b"avif", b"avis"]) {
            Some(Self::Avif)
        } else if tiene(&[b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1"]) {
            Some(Self::Heic)
        } else {
            None
        }
    }
}

/// Foto lista para mostrar: derecha, sin transparencia y ajustada al destino.
pub struct Foto {
    pub mapa: Mapa,
    /// Tamaño del archivo a escala real, ya con la orientación aplicada.
    pub original: (usize, usize),
    /// Puede tener más cuadros. `mapa` es el primero.
    pub animada: bool,
    pub etapas: Etapas,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Etapas {
    pub leer: Duration,
    pub decodificar: Duration,
    pub ajustar: Duration,
}

/// Abre la foto al tamaño exacto con el que entra en `destino`, con hasta `hilos` núcleos.
pub fn abrir(
    ruta: &Path,
    destino: (usize, usize),
    fondo: [u8; 3],
    hilos: usize,
) -> Result<Foto, Error> {
    abrir_con(ruta, destino, fondo, 0, hilos, &siempre)
}

/// 从普通文件或 ZIP 条目读取图片。
pub fn open_source_with_background(
    source: &crate::ImageSource,
    destino: (usize, usize),
    background: AlphaBackground,
    giro: u8,
    hilos: usize,
    permiso: Permiso,
) -> Result<Foto, Error> {
    preparar_fuente(source, destino, (background, giro), true, hilos, permiso)
}

/// 使用指定透明背景模式打开来源的原尺寸图片。
pub fn open_source_full_with_background(
    source: &crate::ImageSource,
    max_lado: usize,
    background: AlphaBackground,
    giro: u8,
    permiso: Permiso,
) -> Result<Foto, Error> {
    preparar_fuente(source, (max_lado, max_lado), (background, giro), false, nucleos(), permiso)
}

fn preparar_fuente(
    source: &crate::ImageSource,
    destino: (usize, usize),
    (background, giro): (AlphaBackground, u8),
    a_pantalla: bool,
    hilos: usize,
    permiso: Permiso,
) -> Result<Foto, Error> {
    let t = Instant::now();
    read_source(source, permiso)
        .and_then(|datos| {
            let leer = t.elapsed();
            let mut foto = a_salvo(|| {
                interpretar_con_fondo(&datos, destino, background, giro, a_pantalla, hilos, permiso)
            })?;
            foto.etapas.leer = leer;
            Ok(foto)
        })
        .map_err(|e| if permiso(Paso::Seguir) { e } else { Error::Cancelada })
}

/// 按来源读取完整图片字节；ZIP 条目只解压该条目，不落临时文件。
pub(crate) fn read_source(source: &crate::ImageSource, permiso: Permiso) -> Result<Vec<u8>, Error> {
    match source {
        crate::ImageSource::File(ruta) => leer(ruta, permiso),
        crate::ImageSource::Zip { archive, entry } => {
            crate::zip_source::read_entry(archive, entry, permiso)
        }
    }
}

/// `giro`: cuántos cuartos de vuelta sumarle a la foto derecha.
pub fn abrir_con(
    ruta: &Path,
    destino: (usize, usize),
    fondo: [u8; 3],
    giro: u8,
    hilos: usize,
    permiso: Permiso,
) -> Result<Foto, Error> {
    abrir_con_fondo(ruta, destino, AlphaBackground::solid(fondo), giro, hilos, permiso)
}

/// 使用指定透明背景模式打开图片。
pub fn abrir_con_fondo(
    ruta: &Path,
    destino: (usize, usize),
    background: AlphaBackground,
    giro: u8,
    hilos: usize,
    permiso: Permiso,
) -> Result<Foto, Error> {
    preparar(ruta, destino, (background, giro), true, hilos, permiso)
}

/// Cuántos hilos vale la pena usar para una sola foto.
pub fn nucleos() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(16)
}

/// Abre la foto a escala real, o lo más grande que admita la GPU si excede `max_lado`.
#[cfg(test)]
pub fn abrir_completa(
    ruta: &Path,
    max_lado: usize,
    fondo: [u8; 3],
    giro: u8,
    permiso: Permiso,
) -> Result<Foto, Error> {
    abrir_completa_fondo(ruta, max_lado, AlphaBackground::solid(fondo), giro, permiso)
}

/// 使用指定透明背景模式打开原尺寸图片。
#[cfg(test)]
pub fn abrir_completa_fondo(
    ruta: &Path,
    max_lado: usize,
    background: AlphaBackground,
    giro: u8,
    permiso: Permiso,
) -> Result<Foto, Error> {
    preparar(ruta, (max_lado, max_lado), (background, giro), false, nucleos(), permiso)
}

fn preparar(
    ruta: &Path,
    destino: (usize, usize),
    (background, giro): (AlphaBackground, u8),
    a_pantalla: bool,
    hilos: usize,
    permiso: Permiso,
) -> Result<Foto, Error> {
    let t = Instant::now();
    leer(ruta, permiso)
        .and_then(|datos| {
            let leer = t.elapsed();
            let mut foto = a_salvo(|| {
                interpretar_con_fondo(&datos, destino, background, giro, a_pantalla, hilos, permiso)
            })?;
            foto.etapas.leer = leer;
            Ok(foto)
        })
        // Una decodificación cortada parece un archivo dañado.
        .map_err(|e| if permiso(Paso::Seguir) { e } else { Error::Cancelada })
}

pub(crate) const MAX_ARCHIVO: u64 = 2 << 30;

fn error_lectura(e: std::io::Error) -> Error {
    match e.kind() {
        std::io::ErrorKind::NotFound => Error::NoEsta,
        std::io::ErrorKind::PermissionDenied => Error::SinPermiso,
        _ => Error::Lectura(e.to_string()),
    }
}

/// Tanto la foto inicial como la reproducción vuelven a comprobar el tamaño al abrir.
pub(crate) fn leer(ruta: &Path, permiso: Permiso) -> Result<Vec<u8>, Error> {
    let archivo = std::fs::File::open(ruta).map_err(error_lectura)?;
    let largo = archivo.metadata().map_err(error_lectura)?.len();
    leer_datos(archivo, largo, permiso)
}

fn leer_datos(mut archivo: impl Read, largo: u64, permiso: Permiso) -> Result<Vec<u8>, Error> {
    if largo > MAX_ARCHIVO {
        return Err(Error::Danada);
    }
    if !permiso(Paso::Leer(largo as usize)) {
        return Err(Error::Cancelada);
    }
    let mut datos = Vec::new();
    datos.try_reserve_exact(largo as usize).map_err(|e| error_lectura(e.into()))?;
    // El archivo puede cambiar mientras se espera el permiso. No agrandar el vector
    // ni entregar una lectura parcial. El byte de comprobación queda fuera del vector.
    archivo.by_ref().take(largo).read_to_end(&mut datos).map_err(error_lectura)?;
    if datos.len() as u64 != largo || archivo.read(&mut [0]).map_err(error_lectura)? != 0 {
        return Err(Error::Danada);
    }
    Ok(datos)
}

/// Un archivo dañado puede hacer tropezar a quien lo decodifica. Que no se lleve puesto al visor.
pub fn a_salvo<T>(abrir: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    catch_unwind(AssertUnwindSafe(abrir)).unwrap_or(Err(Error::Danada))
}

/// Abre una foto que ya está en memoria.
#[cfg(any(test, fuzzing))]
pub fn interpretar(
    datos: &[u8],
    destino: (usize, usize),
    fondo: [u8; 3],
    giro: u8,
    a_pantalla: bool,
    hilos: usize,
    permiso: Permiso,
) -> Result<Foto, Error> {
    interpretar_con_fondo(
        datos,
        destino,
        AlphaBackground::solid(fondo),
        giro,
        a_pantalla,
        hilos,
        permiso,
    )
}

/// 使用指定透明背景模式解析内存中的图片。
pub fn interpretar_con_fondo(
    datos: &[u8],
    destino: (usize, usize),
    background: AlphaBackground,
    giro: u8,
    a_pantalla: bool,
    hilos: usize,
    permiso: Permiso,
) -> Result<Foto, Error> {
    let t = Instant::now();
    let mut animada = false;
    let (mapa, original, orientacion, icc) = if datos.starts_with(&[0xFF, 0xD8]) {
        let o = Orientacion::de_jpeg(datos).girar(giro);
        let max = o.dimensiones(destino.0, destino.1);
        let factores = if a_pantalla { Factores::Potencias } else { Factores::Octavos };
        let perfil = icc_de_jpeg(datos).and_then(|icc| Perfil::leer(&icc));
        // Las partes de una foto que falta girar no son las de la pantalla.
        let derecha = |paso: Paso| match paso {
            Paso::Parte(_) if o != Orientacion::NORMAL => permiso(Paso::Seguir),
            paso => permiso(paso),
        };
        let (mapa, original) =
            jpeg::decodificar(datos, max, factores, hilos, perfil.as_ref(), &derecha)?;
        (mapa, original, o, None)
    } else if svg::es(datos) {
        let o = Orientacion::NORMAL.girar(giro);
        let max = o.dimensiones(destino.0, destino.1);
        let (mapa, original, se_mueve) = svg::abrir(datos, max, background, hilos, permiso)?;
        animada = se_mueve;
        (mapa, original, o, None)
    } else {
        animada = puede_moverse(datos);
        let por_franjas = if !animada && hilos > 1 && datos.starts_with(&png_franjas::FIRMA) {
            png_franjas::abrir(datos, destino, giro, background, permiso)?
        } else {
            None
        };
        let (mapa, original, o, icc) = match por_franjas {
            Some(foto) => foto,
            None => otros_formatos(datos, background, permiso)?,
        };
        (mapa, original, o.girar(giro), icc)
    };
    let decodificar = t.elapsed();
    if !permiso(Paso::Seguir) {
        return Err(Error::Cancelada);
    }

    let t = Instant::now();
    // Reducir antes de girar: hay menos píxeles que mover.
    let max = orientacion.dimensiones(destino.0, destino.1);
    let (w, h) = encajar(mapa.ancho, mapa.alto, max.0, max.1);
    let mut mapa = if (w, h) == (mapa.ancho, mapa.alto) { mapa } else { reducir(&mapa, w, h) };
    // También después de reducir. Los JPEG ya vienen con todo hecho.
    if let Some(p) = icc.and_then(|icc| Perfil::leer(&icc)).filter(|p| !p.es_de_tintas()) {
        p.aplicar(&mut mapa);
    }
    let mapa = orientacion.aplicar(mapa, hilos);
    Ok(Foto {
        mapa,
        original: orientacion.dimensiones(original.0, original.1),
        animada,
        etapas: Etapas { leer: Duration::ZERO, decodificar, ajustar: t.elapsed() },
    })
}

mod png_franjas;

type Decodificada = (Mapa, (usize, usize), Orientacion, Option<Vec<u8>>);

/// PNG, WebP, GIF y BMP; con lo demás se intenta por el sistema. El formato sale del contenido, no de
/// la extensión.
fn otros_formatos(
    datos: &[u8],
    background: AlphaBackground,
    permiso: Permiso,
) -> Result<Decodificada, Error> {
    use image::ImageFormat::{Bmp, Gif, Png, WebP};
    let formato = image::guess_format(datos).ok();
    if !matches!(formato, Some(Png | WebP | Gif | Bmp)) {
        let abrir = SISTEMA.get().ok_or(Error::Danada)?;
        let formato = Formato::leer(datos).ok_or(Error::Danada)?;
        if heif_cortado(datos) {
            return Err(Error::Danada);
        }
        let DelSistema { mut mapa, orientacion, icc, opaca } = abrir(datos, formato, permiso)?;
        let original = (mapa.ancho, mapa.alto);
        let icc = if opaca { icc } else { apoyar_con_perfil(&mut mapa, background, icc) };
        return Ok((mapa, original, orientacion, icc));
    }
    if paleta_cortada(datos) {
        return Err(Error::Danada);
    }
    let error = |_| Error::Danada;
    let mut lector = ImageReader::new(Lector::nuevo(datos, permiso))
        .with_guessed_format()
        .map_err(|_| Error::Danada)?;
    lector.limits(limites());
    let mut d = lector.into_decoder().map_err(error)?;
    let (w, h) = d.dimensions();
    let original = (w as usize, h as usize);
    validar_dimensiones(original.0, original.1)?;
    let orientacion =
        d.orientation().map_or(Orientacion::NORMAL, |o| Orientacion::nueva(o.to_exif() as u32));
    let icc = d.icc_profile().ok().flatten();
    // Lo que no es RGBA de 8 bits se copia para convertirlo.
    let copia = if d.color_type() == ColorType::Rgba8 { 0 } else { original.0 * original.1 * 4 };
    reservar(permiso, d.total_bytes() as usize + copia, original)?;
    if formato == Some(WebP)
        && d.color_type() == ColorType::Rgb8
        && let Some(mapa) = webp::decodificar(datos, original, permiso)?
    {
        return Ok((mapa, original, orientacion, icc));
    }
    let imagen = DynamicImage::from_decoder(d).map_err(error)?;
    let (mut mapa, opaca) = a_mapa(imagen.into_rgba8());
    let icc = if opaca { icc } else { apoyar_con_perfil(&mut mapa, background, icc) };
    Ok((mapa, original, orientacion, icc))
}

/// El fondo ya está en los colores de la pantalla: primero se convierte la foto y después se apoya.
/// Devuelve el perfil que falta aplicar, que ya no es ninguno.
fn apoyar_con_perfil(
    m: &mut Mapa,
    background: AlphaBackground,
    icc: Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    if let Some(p) = icc.and_then(|icc| Perfil::leer(&icc)).filter(|p| !p.es_de_tintas()) {
        p.aplicar(m);
    }
    apoyar_con_fondo(m, background);
    None
}

pub fn limites() -> Limits {
    let mut l = Limits::default();
    l.max_alloc = Some(MAX_PIXELES as u64 * 4);
    l
}

/// Lleva RGBA a BGRA. También dice si es toda opaca.
pub fn a_mapa(imagen: RgbaImage) -> (Mapa, bool) {
    let (ancho, alto) = (imagen.width() as usize, imagen.height() as usize);
    let mut bgrx = imagen.into_raw();
    let mut todas = 255;
    for p in bgrx.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        todas &= p[3];
    }
    (Mapa { ancho, alto, bgrx }, todas == 255)
}

/// 使用指定的透明背景模式处理透明像素。
pub fn apoyar_con_fondo(m: &mut Mapa, background: AlphaBackground) {
    apoyar_filas(&mut m.bgrx, background);
}

/// 按行处理直接的 BGRA/BGRX 像素：
/// 棋盘格模式转换为预乘 alpha，其余模式合成为不透明像素。
pub(crate) fn apoyar_filas(pixeles: &mut [u8], background: AlphaBackground) {
    match background.mode {
        AlphaMode::IgnoreAlpha => {
            for pixel in pixeles.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
        }
        AlphaMode::Checkerboard => {
            // 预乘 alpha 保留透明度，棋盘格改由渲染层在视口坐标绘制。
            for pixel in pixeles.as_chunks_mut::<4>().0 {
                let alpha = pixel[3] as u32;
                if alpha != 255 {
                    for channel in &mut pixel[..3] {
                        *channel = ((*channel as u32 * alpha + 127) / 255) as u8;
                    }
                }
            }
        }
        AlphaMode::White | AlphaMode::Black | AlphaMode::BackgroundColor => {
            let color = background.solid_color();
            for pixel in pixeles.as_chunks_mut::<4>().0 {
                let alpha = pixel[3] as u32;
                if alpha == 255 {
                    continue;
                }
                let missing = 255 - alpha;
                for (channel, bg) in pixel[..3].iter_mut().zip([color[2], color[1], color[0]]) {
                    *channel = ((*channel as u32 * alpha + bg as u32 * missing + 127) / 255) as u8;
                }
                pixel[3] = 255;
            }
        }
    }
}

/// 将预乘 alpha 图片按视口坐标合成到固定棋盘格上，用于 GDI 回退和开屏动画。
pub fn compose_checkerboard(m: &Mapa, offset_x: i64, offset_y: i64) -> Mapa {
    let mut bgrx = vec![0u8; m.ancho * m.alto * 4];
    let row_bytes = m.ancho * 4;
    for y in 0..m.alto {
        let source_row = &m.bgrx[y * row_bytes..(y + 1) * row_bytes];
        let output_row = &mut bgrx[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..m.ancho {
            let source = &source_row[x * 4..x * 4 + 4];
            let output = &mut output_row[x * 4..x * 4 + 4];
            let alpha = source[3] as u32;
            if alpha == 255 {
                output.copy_from_slice(source);
                continue;
            }
            let [r, g, b] = checker_color(offset_x + x as i64, offset_y + y as i64);
            let missing = 255 - alpha;
            let background = [b, g, r];
            for i in 0..3 {
                output[i] = (source[i] as u32 + (background[i] as u32 * missing + 127) / 255)
                    .min(255) as u8;
            }
            output[3] = 255;
        }
    }
    Mapa { ancho: m.ancho, alto: m.alto, bgrx }
}

/// Lo que entrega el decodificador del sistema operativo, en BGRA.
pub struct DelSistema {
    pub mapa: Mapa,
    /// Lo que falta girarla.
    pub orientacion: Orientacion,
    /// El perfil que falta aplicarle, si los colores todavía son los del archivo.
    pub icc: Option<Vec<u8>>,
    /// Si no lo es, el cuarto byte dice cuánto tapa cada píxel, sin multiplicar los otros tres.
    pub opaca: bool,
}

type Sistema = fn(&[u8], Formato, Permiso) -> Result<DelSistema, Error>;
static SISTEMA: OnceLock<Sistema> = OnceLock::new();

/// Con qué abrir los formatos que Zas no trae, como HEIC y AVIF.
pub fn usar_sistema(f: Sistema) {
    _ = SISTEMA.set(f);
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::orientacion::pruebas::app1;
    use image::{ExtendedColorType, ImageEncoder, ImageFormat, Rgba, RgbaImage};
    use moxcms::ColorProfile;
    use std::cell::Cell;
    use std::io::Cursor;
    use std::path::PathBuf;

    const FONDO: [u8; 3] = [10, 20, 30];

    fn guardar(nombre: &str, datos: &[u8]) -> PathBuf {
        let ruta = std::env::temp_dir().join(format!("zas-{}-{nombre}", std::process::id()));
        std::fs::write(&ruta, datos).unwrap();
        ruta
    }

    #[test]
    fn lee_solo_el_tamano_autorizado() {
        let datos = b"foto";
        let permiso = |p: Paso| matches!(p, Paso::Leer(4));
        assert_eq!(leer_datos(&datos[..], 4, &permiso).unwrap(), &datos[..]);
        let mut entrada = Cursor::new(datos);
        assert_eq!(leer_datos(&mut entrada, 3, &permiso), Err(Error::Cancelada));
        assert_eq!(entrada.position(), 0);
    }

    #[test]
    fn el_tope_del_archivo_se_aplica_antes_de_reservar() {
        let nunca = |_: Paso| -> bool { panic!("no debe pedir memoria") };
        assert_eq!(leer_datos(&[][..], MAX_ARCHIVO + 1, &nunca), Err(Error::Danada));
        assert_eq!(leer_datos(&[][..], MAX_ARCHIVO, &|_| false), Err(Error::Cancelada));
    }

    #[test]
    fn rechaza_cambios_de_tamano_sin_leer_el_resto() {
        let mut crece = Cursor::new(b"abcdef");
        assert_eq!(leer_datos(&mut crece, 2, &siempre), Err(Error::Danada));
        assert_eq!(crece.position(), 3);
        assert_eq!(leer_datos(&b"ab"[..], 3, &siempre), Err(Error::Danada));
    }

    /// 40×20: mitad izquierda roja, mitad derecha azul.
    fn jpeg() -> Vec<u8> {
        let rgb: Vec<u8> =
            (0..800).flat_map(|i| if i % 40 < 20 { [255u8, 0, 0] } else { [0, 0, 255] }).collect();
        let imagen = turbojpeg::Image {
            pixels: rgb.as_slice(),
            width: 40,
            pitch: 120,
            height: 20,
            format: turbojpeg::PixelFormat::RGB,
        };
        turbojpeg::compress(imagen, 95, turbojpeg::Subsamp::None).unwrap().to_vec()
    }

    fn pixel(m: &Mapa, x: usize, y: usize) -> &[u8] {
        &m.bgrx[(y * m.ancho + x) * 4..][..3]
    }

    fn parecido(a: &[u8], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) < 12)
    }

    #[test]
    fn un_jpeg_girado_sale_derecho_y_del_tamano_pedido() {
        let mut j = jpeg();
        j.splice(2..2, app1(6, true));
        let ruta = guardar("girado.jpg", &j);
        // Orientación 6: lo que estaba a la izquierda queda arriba.
        let f = abrir(&ruta, (100, 20), FONDO, 4).unwrap();
        assert_eq!((f.original, f.mapa.ancho, f.mapa.alto), ((20, 40), 10, 20));
        assert!(parecido(pixel(&f.mapa, 5, 2), [0, 0, 255]), "arriba va el rojo");
        assert!(parecido(pixel(&f.mapa, 5, 17), [255, 0, 0]), "abajo va el azul");
        let c = abrir_completa(&ruta, 16384, FONDO, 0, &siempre).unwrap();
        assert_eq!((c.mapa.ancho, c.mapa.alto), (20, 40));
        std::fs::remove_file(ruta).unwrap();
    }

    #[test]
    fn las_partes_adelantadas_arman_la_foto_terminada() {
        let (w, h) = (1500, 1100);
        let mut azar = 5u32;
        let rgb: Vec<u8> = (0..w * h * 3)
            .map(|i| {
                azar = azar.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (i / w / 14) as u8 ^ ((azar >> 16) as u8 & 63)
            })
            .collect();
        let pixels = rgb.as_slice();
        let format = turbojpeg::PixelFormat::RGB;
        let imagen = turbojpeg::Image { pixels, width: w, pitch: w * 3, height: h, format };
        let simple = turbojpeg::compress(imagen, 92, turbojpeg::Subsamp::Sub2x2).unwrap().to_vec();
        let mut con_perfil = simple.clone();
        let icc = ColorProfile::new_display_p3().encode().unwrap();
        let mut segmento = vec![0xFF, 0xE2];
        segmento.extend((icc.len() as u16 + 16).to_be_bytes());
        segmento.extend(b"ICC_PROFILE\0\x01\x01");
        segmento.extend(icc);
        con_perfil.splice(2..2, segmento);

        let sin_repartir = |j: &[u8], destino| {
            interpretar(j, destino, FONDO, 0, true, 1, &siempre).unwrap().mapa.bgrx
        };
        assert!(sin_repartir(&simple, (900, 700)) != sin_repartir(&con_perfil, (900, 700)));
        for j in [&simple, &con_perfil] {
            for destino in [(2000, 2000), (900, 700)] {
                let armada = std::cell::RefCell::new(Vec::new());
                let filas = Cell::new(0);
                let permiso = |paso: Paso| {
                    if let Paso::Parte(p) = paso {
                        let mut a = armada.borrow_mut();
                        a.resize(p.ancho * p.alto * 4, 0);
                        a[p.y * p.ancho * 4..][..p.pixeles.len()].copy_from_slice(p.pixeles);
                        filas.set(filas.get() + p.pixeles.len() / p.ancho / 4);
                    }
                    true
                };
                let f = interpretar(j, destino, FONDO, 0, true, 4, &permiso).unwrap();
                assert_eq!(filas.get(), f.mapa.alto, "cada fila una sola vez");
                assert!(armada.into_inner() == f.mapa.bgrx);
                assert!(f.mapa.bgrx == sin_repartir(j, destino));

                // Girada no hay nada que adelantar, y si deja de hacer falta se corta.
                let ninguna = |paso: Paso| !matches!(paso, Paso::Parte(_));
                assert!(interpretar(j, destino, FONDO, 1, true, 4, &ninguna).is_ok());
                let sigue = Cell::new(true);
                let cortar = |paso: Paso| {
                    sigue.set(sigue.get() && !matches!(paso, Paso::Parte(_)));
                    sigue.get()
                };
                let r = interpretar(j, destino, FONDO, 0, true, 4, &cortar);
                assert_eq!(r.err(), Some(Error::Cancelada));
            }
        }
    }

    #[test]
    fn el_giro_se_suma_al_de_la_camara_y_la_foto_entra_igual() {
        let (rojo, azul) = ([0, 0, 255], [255, 0, 0]);
        let mut acostado = jpeg();
        acostado.splice(2..2, app1(6, true));
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_fn(40, 20, |x, _| {
            Rgba([255 * (x < 20) as u8, 0, 255 * (x >= 20) as u8, 255])
        })
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
        // De qué lado queda el rojo tras cada cuarto de vuelta: 0 izquierda, 1 arriba, 2 derecha, 3 abajo.
        for (nombre, datos, al_abrir) in
            [("g.jpg", jpeg(), 0), ("g6.jpg", acostado, 1), ("g.png", png.into_inner(), 0)]
        {
            let ruta = guardar(nombre, &datos);
            for giro in 0..4u8 {
                let lado = (al_abrir + giro as usize) % 4;
                let parada = lado % 2 == 1;
                let entera = if parada { (20, 40) } else { (40, 20) };
                let chica = if parada { (10, 20) } else { (20, 10) };
                let f = abrir_con(&ruta, (20, 20), FONDO, giro, 2, &siempre).unwrap();
                let c = abrir_completa(&ruta, 16384, FONDO, giro, &siempre).unwrap();
                assert_eq!((f.original, (f.mapa.ancho, f.mapa.alto)), (entera, chica));
                assert_eq!((c.original, (c.mapa.ancho, c.mapa.alto)), (entera, entera));
                for m in [&f.mapa, &c.mapa] {
                    let (w, h) = (m.ancho, m.alto);
                    let puntas = [(1, h / 2), (w / 2, 1), (w - 2, h / 2), (w / 2, h - 2)];
                    let ver = |l: usize| pixel(m, puntas[l % 4].0, puntas[l % 4].1);
                    assert!(parecido(ver(lado), rojo), "{nombre} {giro}");
                    assert!(parecido(ver(lado + 2), azul), "{nombre} {giro}");
                }
            }
            std::fs::remove_file(ruta).unwrap();
        }
    }

    #[test]
    fn un_png_con_la_paleta_cortada_da_error_y_un_tropiezo_ajeno_tambien() {
        let trozo = |tipo: &[u8; 4], datos: &[u8]| {
            let mut v = (datos.len() as u32).to_be_bytes().to_vec();
            v.extend(tipo);
            v.extend(datos);
            v.extend(crc32(&v[4..]).to_be_bytes());
            v
        };
        for largo in [3, 6, 4, 5, 49, 50] {
            let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
            png.extend(trozo(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 3, 0, 0, 0]));
            png.extend(trozo(b"PLTE", &vec![7; largo]));
            // Los dos bytes de un píxel, comprimidos sin comprimir.
            png.extend(trozo(b"IDAT", &[0x78, 1, 1, 2, 0, 0xFD, 0xFF, 0, 0, 0, 2, 0, 1]));
            png.extend(trozo(b"IEND", b""));
            let ruta = guardar("paleta.png", &png);
            let r = abrir(&ruta, (9, 9), FONDO, 1).map(|f| f.mapa.bgrx);
            let bien = if largo % 3 == 0 { Ok(vec![7, 7, 7, 255]) } else { Err(Error::Danada) };
            assert_eq!(r, bien, "{largo}");
            std::fs::remove_file(ruta).unwrap();
        }
        assert_eq!(a_salvo::<()>(|| panic!("a propósito")), Err(Error::Danada));
    }

    fn crc32(datos: &[u8]) -> u32 {
        !datos.iter().fold(!0, |c, &b| {
            (0..8).fold(c ^ b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 })
        })
    }

    #[test]
    fn abre_los_demas_formatos_y_apoya_la_transparencia_en_el_fondo() {
        let img =
            RgbaImage::from_fn(8, 4, |x, _| Rgba([200, 100, 50, if x < 4 { 255 } else { 0 }]));
        for (formato, nombre, alfa) in [
            (ImageFormat::Png, "a.png", true),
            (ImageFormat::WebP, "a.webp", true),
            (ImageFormat::Gif, "a.gif", true),
            (ImageFormat::Bmp, "a.bmp", true),
        ] {
            let mut datos = Cursor::new(Vec::new());
            img.write_to(&mut datos, formato).unwrap();
            // Extensión equivocada a propósito: manda el contenido.
            let ruta = guardar(&format!("{nombre}.jpg"), datos.get_ref());
            let f = abrir(&ruta, (100, 100), FONDO, 4).unwrap();
            assert_eq!((f.mapa.ancho, f.mapa.alto, f.original), (8, 4, (8, 4)), "{nombre}");
            assert!(parecido(pixel(&f.mapa, 0, 0), [50, 100, 200]), "{nombre}");
            assert!(!alfa || pixel(&f.mapa, 7, 3) == [30, 20, 10], "{nombre}");
            std::fs::remove_file(ruta).unwrap();
        }
    }

    #[test]
    fn un_jpeg_cortado_se_muestra_y_la_basura_da_error() {
        let j = jpeg();
        let cortado = guardar("cortado.jpg", &j[..j.len() - 20]);
        assert!(abrir(&cortado, (100, 100), FONDO, 4).is_ok());
        std::fs::remove_file(cortado).unwrap();
        for (nombre, datos) in
            [("vacio.jpg", &b""[..]), ("texto.png", b"hola"), ("solo-inicio.jpg", b"\xFF\xD8\xFF")]
        {
            let ruta = guardar(nombre, datos);
            assert!(abrir(&ruta, (100, 100), FONDO, 4).is_err(), "{nombre}");
            std::fs::remove_file(ruta).unwrap();
        }
        assert_eq!(
            abrir(Path::new("/no/existe.jpg"), (9, 9), FONDO, 4).err().unwrap(),
            Error::NoEsta
        );
    }

    /// Un PNG de 4×4, todo de un color, con ese perfil.
    fn png_con_perfil(pixel: &[u8], color: ExtendedColorType, perfil: &ColorProfile) -> Vec<u8> {
        let mut v = Vec::new();
        let mut e = image::codecs::png::PngEncoder::new(&mut v);
        e.set_icc_profile(perfil.encode().unwrap()).unwrap();
        e.write_image(&pixel.repeat(16), 4, 4, color).unwrap();
        v
    }

    #[test]
    fn el_perfil_de_la_foto_no_cambia_el_color_del_fondo() {
        use ExtendedColorType::{La8, Rgba8};
        const AZUL: [u8; 3] = [40, 90, 200];
        let (p3, gris) = (ColorProfile::new_display_p3(), ColorProfile::new_gray_with_gamma(1.0));
        // P3 (200, 150, 100) es (209, 147, 91) en sRGB; el gris lineal 55 es 128.
        for (nombre, datos, bgr) in [
            ("p3-nada", png_con_perfil(&[200, 150, 100, 0], Rgba8, &p3), [200, 90, 40]),
            ("p3-todo", png_con_perfil(&[200, 150, 100, 255], Rgba8, &p3), [91, 147, 209]),
            ("p3-medio", png_con_perfil(&[200, 150, 100, 128], Rgba8, &p3), [145, 119, 125]),
            ("gris-nada", png_con_perfil(&[55, 0], La8, &gris), [200, 90, 40]),
            ("gris-todo", png_con_perfil(&[55, 255], La8, &gris), [128, 128, 128]),
            ("gris-medio", png_con_perfil(&[55, 128], La8, &gris), [164, 109, 84]),
        ] {
            let ruta = guardar(nombre, &datos);
            let m = abrir(&ruta, (100, 100), AZUL, 4).unwrap().mapa;
            let p = pixel(&m, 1, 1);
            assert!(p.iter().zip(bgr).all(|(a, b)| a.abs_diff(b) <= 2), "{nombre}: {p:?}");
            std::fs::remove_file(ruta).unwrap();
        }
    }

    #[test]
    fn los_modos_de_fondo_transparente_se_aplican_solo_a_los_pixeles_transparentes() {
        let build = |color: [u8; 4]| Mapa { ancho: 30, alto: 30, bgrx: color.repeat(30 * 30) };
        // 棋盘格模式只预乘 alpha，不在像素里烘焙网格。
        let mut transparent = build([0, 0, 0, 0]);
        apoyar_con_fondo(&mut transparent, AlphaBackground::default());
        assert_eq!(pixel(&transparent, 0, 0), [0, 0, 0]);
        assert_eq!(transparent.bgrx[3], 0);

        let mut semitransparent = build([50, 100, 200, 128]);
        apoyar_con_fondo(
            &mut semitransparent,
            AlphaBackground::new(AlphaMode::Checkerboard, [0; 3]),
        );
        let premult = |channel: u8| ((channel as u32 * 128 + 127) / 255) as u8;
        assert_eq!(pixel(&semitransparent, 0, 0), [premult(50), premult(100), premult(200)]);
        assert_eq!(semitransparent.bgrx[3], 128);

        // 固定棋盘格按视口坐标平铺，换偏移后图案随之固定平移。
        let composed = compose_checkerboard(&transparent, 0, 0);
        assert_eq!(pixel(&composed, 0, 0), [255, 255, 255]);
        assert_eq!(pixel(&composed, 15, 0), [204, 204, 204]);
        assert_eq!(pixel(&composed, 0, 15), [204, 204, 204]);
        assert_eq!(pixel(&composed, 15, 15), [255, 255, 255]);
        let shifted = compose_checkerboard(&transparent, 15, 0);
        assert_eq!(pixel(&shifted, 0, 0), [204, 204, 204]);
        assert_eq!(pixel(&shifted, 15, 0), [255, 255, 255]);
        let semitransparent_composed = compose_checkerboard(&semitransparent, 0, 0);
        let over =
            |channel: u8, bg: u32| ((premult(channel) as u32) + (bg * 127 + 127) / 255) as u8;
        assert_eq!(
            pixel(&semitransparent_composed, 0, 0),
            [over(50, 255), over(100, 255), over(200, 255)]
        );

        // 白色、黑色和自定义背景色。
        for (mode, expected) in [
            (AlphaMode::White, [255, 255, 255]),
            (AlphaMode::Black, [0, 0, 0]),
            (AlphaMode::BackgroundColor, [30, 20, 10]),
        ] {
            let mut map = build([0, 0, 0, 0]);
            apoyar_con_fondo(&mut map, AlphaBackground::new(mode, [10, 20, 30]));
            assert_eq!(pixel(&map, 0, 0), expected, "{mode:?}");
        }

        // 忽略 alpha：RGB 原样保留，只把 alpha 设为不透明。
        let mut ignore = build([10, 20, 30, 0]);
        apoyar_con_fondo(&mut ignore, AlphaBackground::new(AlphaMode::IgnoreAlpha, [1, 2, 3]));
        assert_eq!(pixel(&ignore, 0, 0), [10, 20, 30]);
        assert_eq!(ignore.bgrx[3], 255);

        // 不透明像素在所有模式下保持不变。
        let mut opaque = build([10, 20, 30, 255]);
        apoyar_con_fondo(&mut opaque, AlphaBackground::default());
        assert_eq!(pixel(&opaque, 0, 0), [10, 20, 30]);
        assert_eq!(pixel(&opaque, 10, 10), [10, 20, 30]);

        // 整条解码管线保留透明信息，再由渲染层合成固定网格。
        let image = RgbaImage::from_fn(20, 12, |x, _| {
            if x < 15 { Rgba([200, 100, 50, 0]) } else { Rgba([200, 100, 50, 255]) }
        });
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).unwrap();
        let foto = interpretar_con_fondo(
            bytes.get_ref(),
            (20, 12),
            AlphaBackground::default(),
            0,
            true,
            1,
            &siempre,
        )
        .unwrap();
        assert_eq!(foto.mapa.bgrx[3], 0);
        assert_eq!(pixel(&foto.mapa, 15, 0), [50, 100, 200]);
        let compuesta = compose_checkerboard(&foto.mapa, 0, 0);
        assert_eq!(pixel(&compuesta, 0, 0), [255, 255, 255]);
        assert_eq!(pixel(&compuesta, 15, 0), [50, 100, 200]);
    }

    #[test]
    fn deja_de_decodificar_cuando_ya_no_hace_falta() {
        let mut azar = 7u32;
        let ruido = RgbaImage::from_fn(400, 300, |_, _| {
            azar = azar.wrapping_mul(1_103_515_245).wrapping_add(12345);
            Rgba((azar >> 4).to_le_bytes())
        });
        let mut datos = Cursor::new(Vec::new());
        ruido.write_to(&mut datos, ImageFormat::Png).unwrap();
        let ruta = guardar("ruido.png", datos.get_ref());
        let pasos = Cell::new(0);
        let hasta = |n: usize| {
            pasos.set(0);
            let permiso = |_: Paso| {
                pasos.set(pasos.get() + 1);
                pasos.get() <= n
            };
            abrir_con(&ruta, (100, 100), FONDO, 0, 1, &permiso).map(|_| ())
        };
        assert_eq!(hasta(usize::MAX), Ok(()));
        let total = pasos.get();
        assert!(total > 50, "pregunta poco: {total}");
        for n in [0, 1, 2, 5, total / 2, total - 1] {
            assert_eq!(hasta(n), Err(Error::Cancelada), "{n}");
            assert!(pasos.get() <= n + 3, "siguió trabajando: {} de {n}", pasos.get());
        }
        std::fs::remove_file(ruta).unwrap();
    }
}


