//! Pintor principal: Direct2D sobre una cadena de intercambio de Direct3D 11.

use crate::apertura::Vuelo;
use crate::compositor::Compuesta;
use crate::ui::{Border, Color as UiColor, TextAlign, UiCommand, UiFrame};
use crate::{dinamico, idioma, ventana};
use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::{DXGI_STATUS_OCCLUDED, E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::{Common::*, *};
use windows::core::{HSTRING, Interface, PCWSTR, Result};
use windows_numerics::{Matrix3x2, Vector2};
use zas_nucleo::marca::{CHISPA, Pose, TINTA};
use zas_nucleo::{AlphaBackground, AlphaMode, Foto, Mapa, Rectangulo};

/// Lo que tarda en crearse y no depende de la ventana: se hace en otro hilo.
pub struct Dispositivos {
    dxgi: IDXGIDevice1,
    d2d: ID2D1Device,
    provisional: bool,
}

// Se crean en un hilo y se entregan al de la ventana; nunca se usan desde dos a la vez.
unsafe impl Send for Dispositivos {}

impl Dispositivos {
    /// El controlador de una tarjeta gráfica puede tardar 200 ms en cargarse. WARP dibuja con el
    /// procesador y está listo en unos 15: con `provisional` alcanza para la primera foto, y la
    /// tarjeta toma la posta después (ver `Gpu::relevar`).
    pub fn crear(provisional: bool) -> Result<Self> {
        let warp = || dinamico::dispositivo_d3d(D3D_DRIVER_TYPE_WARP);
        let d3d = if provisional {
            warp()?
        } else {
            // Sin tarjeta utilizable, WARP hace lo mismo.
            dinamico::dispositivo_d3d(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| warp())?
        };
        let dxgi: IDXGIDevice1 = d3d.cast()?;
        let d2d = dinamico::dispositivo_d2d(&dxgi.cast()?)?;
        Ok(Self { dxgi, d2d, provisional })
    }

    fn cadena(
        &self,
        (ancho, alto): (usize, usize),
        lienzo: Option<HWND>,
    ) -> Result<IDXGISwapChain1> {
        let compuesta = lienzo.is_none();
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: ancho.max(1) as u32,
            Height: alto.max(1) as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            // Son los valores que exige cada tipo de salida.
            Scaling: if compuesta { DXGI_SCALING_STRETCH } else { DXGI_SCALING_NONE },
            AlphaMode: if compuesta {
                DXGI_ALPHA_MODE_PREMULTIPLIED
            } else {
                DXGI_ALPHA_MODE_UNSPECIFIED
            },
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        unsafe {
            // Un solo cuadro en cola: lo que se ve sigue de cerca al ratón.
            self.dxgi.SetMaximumFrameLatency(1)?;
            let fabrica: IDXGIFactory2 = self.dxgi.GetAdapter()?.GetParent()?;
            let Some(h) = lienzo else {
                return fabrica.CreateSwapChainForComposition(&self.dxgi, &desc, None);
            };
            let cadena = fabrica.CreateSwapChainForHwnd(&self.dxgi, h, &desc, None, None)?;
            _ = fabrica.MakeWindowAssociation(h, DXGI_MWA_NO_ALT_ENTER);
            Ok(cadena)
        }
    }

    fn contexto(&self) -> Result<(ID2D1DeviceContext, ID2D1SolidColorBrush)> {
        unsafe {
            let contexto = self.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            contexto.SetDpi(96.0, 96.0);
            // El suavizado por colores de ClearType necesita saber qué hay detrás del texto.
            contexto.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let pincel = contexto.CreateSolidColorBrush(&color(BLANCO, 1.0), None)?;
            Ok((contexto, pincel))
        }
    }
}

pub struct Gpu {
    contexto: ID2D1DeviceContext,
    cadena: IDXGISwapChain1,
    /// Se crea con el primer texto: la primera foto no lleva ninguno.
    texto: OnceCell<IDWriteFactory>,
    pincel: ID2D1SolidColorBrush,
    logo: Option<(ID2D1PathGeometry, ID2D1PathGeometry)>,
    /// 把 Logo 作为整体淡入淡出，避免交叉处 alpha 叠加。
    capa_logo: Option<ID2D1Layer>,
    /// 固定在视口坐标的棋盘格画刷；仅在棋盘格模式下创建。
    cuadricula: Option<ID2D1BitmapBrush1>,
    /// 通用叠加 UI 的文字布局缓存，内容和尺寸不变时复用。
    ui_texts: Vec<CachedText>,
    /// 上一张/下一张图片的 GPU 纹理预热缓存，最多两张。
    texture_cache: Vec<CachedTexture>,
    tamano: (f32, f32),
    provisional: bool,
    /// Va al final para que se destruya después de la cadena que dibuja en ella.
    salida: Salida,
}

/// Por dónde llega a la pantalla lo que se dibuja.
enum Salida {
    /// Superficie propia encima de la ventana: mezclar GDI y GPU en una misma no es confiable.
    /// Es opaca, y lo más directo cuando no hace falta más.
    Lienzo { lienzo: Lienzo, a_la_vista: bool },
    /// Por el compositor: permite el fondo traslúcido y el efecto de apertura.
    Compuesta { ventana: HWND, c: Box<Compuesta> },
}

struct Lienzo(HWND);

impl Drop for Lienzo {
    fn drop(&mut self) {
        ventana::destruir(self.0);
    }
}

pub type Textura = ID2D1Bitmap1;

/// 预上传的相邻图片纹理上限，保留当前浏览方向最近使用的约三张。
const TEXTURE_CACHE_LIMIT: usize = 3;

/// 预上传的相邻图片纹理；保留 `Foto` 以确认缓存仍对应同一次解码结果。
struct CachedTexture {
    path: PathBuf,
    foto: Arc<Foto>,
    textura: Textura,
}

/// Todo lo que puede haber en un cuadro, de atrás hacia adelante.
#[derive(Default)]
pub struct Escena<'a> {
    /// Color y opacidad. La opacidad solo cuenta con la salida compuesta.
    pub fondo: ([u8; 3], f32),
    pub foto: Option<(&'a Textura, Rectangulo)>,
    /// 切换期间旧图的透明度 0~1。
    pub previous_photo_opacity: f32,
    /// 切换期间需要淡出的旧图。
    pub previous_photo: Option<(&'a Textura, Rectangulo)>,
    pub logo: Option<Pose>,
    /// Opacidad del logo y de la invitación durante la entrada.
    pub opacidad: f32,
    /// Texto grande al centro, o debajo del logo.
    pub mensaje: Option<&'a str>,
    /// 文本和透明度，绘制在底部深色胶囊上。
    pub rotulo: Option<(&'a str, f32)>,
    /// 进入/退出缩放系数，绘制在底部信息条左侧。
    pub cargando: Option<f32>,
    /// 1.0 a 96 ppp.
    pub densidad: f32,
    /// 当前透明背景模式，用于决定是否在图片矩形内绘制固定棋盘格。
    pub alpha_background: AlphaBackground,
    /// 通用视口叠加 UI；没有 GPU 或欢迎页时为空。
    pub ui: Option<UiFrame<'a>>,
}

/// 通用 UI 文字布局缓存项。
struct CachedText {
    text: String,
    size_bits: u32,
    width_bits: u32,
    align: TextAlign,
    layout: IDWriteTextLayout,
}

fn d2d_color(c: UiColor, opacity: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r.clamp(0.0, 1.0),
        g: c.g.clamp(0.0, 1.0),
        b: c.b.clamp(0.0, 1.0),
        a: (c.a * opacity).clamp(0.0, 1.0),
    }
}

fn ui_text_alignment(align: TextAlign) -> DWRITE_TEXT_ALIGNMENT {
    match align {
        TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
        TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
    }
}

fn color([r, g, b]: [u8; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}


const BLANCO: [u8; 3] = [255; 3];
const FORMATO: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
const FORMATO_TEXTO: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};
/// 棋盘格在视口坐标中的格子边长与两种颜色。
const CHECKER_CELL: u32 = 15;
const CHECKER_LIGHT: [u8; 4] = [255, 255, 255, 255];
const CHECKER_DARK: [u8; 4] = [204, 204, 204, 255];

impl Gpu {
    /// Con `compuesta` sale por el compositor. Si no se puede, sale por un lienzo opaco.
    pub fn nueva(
        d: Dispositivos,
        padre: HWND,
        tamano: (usize, usize),
        compuesta: bool,
    ) -> Result<Self> {
        if compuesta {
            match Self::sobre(&d, padre, tamano, true) {
                Err(e) => ventana::registrar(&format!("sin compositor: {e}")),
                lista => return lista,
            }
        }
        Self::sobre(&d, padre, tamano, false)
    }

    fn sobre(
        d: &Dispositivos,
        padre: HWND,
        (ancho, alto): (usize, usize),
        compuesta: bool,
    ) -> Result<Self> {
        let (cadena, salida) = if compuesta {
            let cadena = d.cadena((ancho, alto), None)?;
            let c = Compuesta::nueva(padre, &d.dxgi, &cadena, (ancho, alto))?;
            (cadena, Salida::Compuesta { ventana: padre, c: Box::new(c) })
        } else {
            let lienzo = Lienzo(ventana::crear_lienzo(padre, (ancho, alto))?);
            (d.cadena((ancho, alto), Some(lienzo.0))?, Salida::Lienzo { lienzo, a_la_vista: false })
        };
        let (contexto, pincel) = d.contexto()?;
        let mut g = Self {
            salida,
            contexto,
            cadena,
            texto: OnceCell::new(),
            pincel,
            logo: None,
            capa_logo: None,
            cuadricula: None,
            ui_texts: Vec::new(),
            texture_cache: Vec::new(),
            tamano: (0.0, 0.0),
            provisional: d.provisional,
        };
        g.enlazar((ancho, alto))?;
        Ok(g)
    }

    /// Sirve para la primera foto, pero falta que la tarjeta gráfica tome la posta.
    pub fn es_provisional(&self) -> bool {
        self.provisional
    }

    /// Sigue dibujando con otra gráfica, en la misma salida del compositor. Las texturas de antes
    /// ya no sirven. Lo que está a la vista cambia recién con el próximo dibujo.
    pub fn relevar(&mut self, d: Dispositivos, tamano: (usize, usize)) -> Result<()> {
        let Salida::Compuesta { c, .. } = &mut self.salida else { return Ok(()) };
        let cadena = d.cadena(tamano, None)?;
        let (contexto, pincel) = d.contexto()?;
        c.relevar(&cadena)?;
        (self.contexto, self.pincel, self.cadena) = (contexto, pincel, cadena);
        self.logo = None;
        self.capa_logo = None;
        self.cuadricula = None;
        self.ui_texts.clear();
        self.texture_cache.clear();
        self.provisional = d.provisional;
        self.enlazar(tamano)
    }

    pub fn es_compuesta(&self) -> bool {
        matches!(self.salida, Salida::Compuesta { .. })
    }

    /// Pide otro cuadro para cuando la ventana se desocupe.
    pub fn repintar(&self) {
        match &self.salida {
            Salida::Lienzo { lienzo, .. } => ventana::repintar(lienzo.0),
            Salida::Compuesta { ventana, .. } => ventana::repintar_sin_borrar(*ventana),
        }
    }

    /// Prepara el efecto de apertura. `false` si esta salida no puede hacerlo.
    pub fn despegar(&mut self, v: &Vuelo, mapa: &Mapa, fondo: ([u8; 3], f32)) -> bool {
        let Salida::Compuesta { c, .. } = &mut self.salida else { return false };
        c.despegar(v, mapa, fondo)
            .inspect_err(|e| ventana::registrar(&format!("sin efecto compuesto: {e}")))
            .is_ok()
    }

    pub fn iniciar_vuelo(&self) -> Result<()> {
        let Salida::Compuesta { c, .. } = &self.salida else { return Ok(()) };
        c.iniciar_vuelo()
    }

    pub fn terminar_vuelo(&mut self, falta: Duration, fondo: ([u8; 3], f32)) -> Result<()> {
        let Salida::Compuesta { c, .. } = &mut self.salida else { return Ok(()) };
        c.terminar_vuelo(falta, fondo)
    }

    pub fn redimensionar(&mut self, tamano: (usize, usize)) -> Result<()> {
        match &self.salida {
            Salida::Lienzo { lienzo, .. } => ventana::acomodar_lienzo(lienzo.0, tamano),
            Salida::Compuesta { c, .. } => c.acomodar(tamano)?,
        }
        unsafe {
            // Nadie puede tener tomado el búfer mientras cambia de tamaño.
            self.contexto.SetTarget(None);
            self.cadena.ResizeBuffers(
                0,
                tamano.0.max(1) as u32,
                tamano.1.max(1) as u32,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
        }
        self.enlazar(tamano)?;
        self.texture_cache.clear();
        Ok(())
    }

    fn enlazar(&mut self, tamano: (usize, usize)) -> Result<()> {
        let mut formato = FORMATO;
        if self.es_compuesta() {
            formato.alphaMode = D2D1_ALPHA_MODE_PREMULTIPLIED;
        }
        unsafe {
            let superficie: IDXGISurface = self.cadena.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: formato,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let destino = self.contexto.CreateBitmapFromDxgiSurface(&superficie, Some(&props))?;
            self.contexto.SetTarget(&destino);
        }
        self.tamano = (tamano.0 as f32, tamano.1 as f32);
        Ok(())
    }

    /// Lado más grande que admite una textura en esta tarjeta.
    pub fn max_lado(&self) -> usize {
        unsafe { self.contexto.GetMaximumBitmapSize() as usize }
    }

    pub fn subir(&self, m: &Mapa) -> Result<Textura> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: FORMATO_TEXTO,
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let tamano = D2D_SIZE_U { width: m.ancho as u32, height: m.alto as u32 };
        let datos = Some(m.bgrx.as_ptr().cast());
        unsafe { self.contexto.CreateBitmap(tamano, datos, m.ancho as u32 * 4, &props) }
    }

    /// 相邻图片纹理是否已经预热在当前显卡上；命中时把它移到最近使用位置。
    pub fn has_cached_texture(&mut self, path: &Path, foto: &Arc<Foto>) -> bool {
        let Some(index) = self
            .texture_cache
            .iter()
            .position(|cached| cached.path == path && Arc::ptr_eq(&cached.foto, foto))
        else {
            return false;
        };
        let cached = self.texture_cache.remove(index);
        self.texture_cache.push(cached);
        true
    }

    /// 取出当前图片的预热纹理，命中后从缓存移除，改由当前图片持有。
    pub fn take_cached_texture(&mut self, path: &Path, foto: &Arc<Foto>) -> Option<Textura> {
        let index = self
            .texture_cache
            .iter()
            .position(|cached| cached.path == path && Arc::ptr_eq(&cached.foto, foto))?;
        Some(self.texture_cache.remove(index).textura)
    }

    /// 存入相邻图片纹理，只保留最近预热的三张。
    pub fn store_cached_texture(&mut self, path: PathBuf, foto: Arc<Foto>, textura: Textura) {
        self.texture_cache.retain(|cached| cached.path != path);
        while self.texture_cache.len() >= TEXTURE_CACHE_LIMIT {
            self.texture_cache.remove(0);
        }
        self.texture_cache.push(CachedTexture { path, foto, textura });
    }

    pub fn clear_texture_cache(&mut self) {
        self.texture_cache.clear();
    }

    /// 仅更新已上传纹理中的变化区域；`m` 仍是完整图像。
    pub fn retocar(
        &self,
        t: &Textura,
        m: &Mapa,
        (x, y, ancho, alto): (usize, usize, usize, usize),
    ) -> Result<()> {
        let mide = unsafe { t.GetPixelSize() };
        let entra = x + ancho <= m.ancho && y + alto <= m.alto && ancho * alto > 0;
        if !entra || (mide.width as usize, mide.height as usize) != (m.ancho, m.alto) {
            return Err(E_INVALIDARG.into());
        }
        let zona = D2D_RECT_U {
            left: x as u32,
            top: y as u32,
            right: (x + ancho) as u32,
            bottom: (y + alto) as u32,
        };
        let datos = m.bgrx[(y * m.ancho + x) * 4..].as_ptr().cast();
        // 读取 `alto` 行、每行 `ancho` 个像素的数据，前面已确认不会越界。
        unsafe { t.CopyFromMemory(Some(&zona), datos, m.ancho as u32 * 4) }
    }

    /// Pinta y presenta. Devuelve `false` si la ventana está tapada y no hace falta apurarse.
    pub fn dibujar(&mut self, e: &Escena) -> Result<bool> {
        unsafe {
            self.contexto.BeginDraw();
            // Compuesta, el fondo lo pone el telón: acá queda el hueco.
            let limpio =
                if self.es_compuesta() { color([0; 3], 0.0) } else { color(e.fondo.0, 1.0) };
            self.contexto.Clear(Some(&limpio));
            // Sin un texto o sin el logo el cuadro igual sirve: no es motivo para perder la GPU.
            if let Err(e) = self.componer(e) {
                ventana::registrar(&format!("no se pudo componer: {e}"));
            }
            self.contexto.EndDraw(None, None)?;
            let r = self.cadena.Present(1, DXGI_PRESENT(0));
            r.ok()?;
            match &mut self.salida {
                Salida::Compuesta { c, .. } => c.confirmar(e.fondo)?,
                Salida::Lienzo { lienzo, a_la_vista } if !*a_la_vista => {
                    // Recién ahora hay algo que mostrar: antes taparía la foto con un cuadro vacío.
                    *a_la_vista = true;
                    ventana::revelar_lienzo(lienzo.0);
                    return self.dibujar(e);
                }
                Salida::Lienzo { .. } => {}
            }
            Ok(r != DXGI_STATUS_OCCLUDED)
        }
    }

    unsafe fn componer(&mut self, e: &Escena) -> Result<()> {
        let (ancho, alto) = self.tamano;
        let k = e.densidad;
        unsafe {
            // 新图在下层保持不透明，旧图叠在上方淡出；透明区域始终透出同一层棋盘格。
            let current = e.foto;
            let previous = e.previous_photo;
            if let Some((texture, (x, y, w, h))) = current {
                if e.alpha_background.mode == AlphaMode::Checkerboard {
                    // 棋盘格只铺当前图片自己的区域，旧图淡出时多出来的区域不能残留网格。
                    let destino = rect(x as f32, y as f32, w as f32, h as f32);
                    self.dibujar_cuadricula(&destino)?;
                }
                self.draw_photo(texture, (x, y, w, h), 1.0)?;
            }
            if let Some((texture, rectangle)) = previous {
                let opacity = e.previous_photo_opacity.clamp(0.0, 1.0);
                self.draw_photo(texture, rectangle, opacity)?;
            }
            let mut linea = alto / 2.0;
            if let Some(pose) = e.logo {
                let escala = (380.0 * k).min(ancho * 0.6) / 386.0;
                let arriba = alto * 0.44 - 62.0 * escala;
                self.dibujar_logo(pose, escala, ancho / 2.0 - 173.0 * escala, arriba, e.opacidad)?;
                linea = arriba + 124.0 * escala + 64.0 * k;
            }
            if let Some(texto) = e.mensaje {
                let t = self.componer_texto(texto, 17.0 * k, ancho - 48.0 * k)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                t.GetMetrics(&mut m)?;
                let punto = Vector2 { x: 24.0 * k, y: linea - m.height / 2.0 };
                if e.logo.is_none() {
                    // Sobre la foto o el escritorio no se sabe qué hay detrás.
                    let (w, h) = (m.width + 48.0 * k, m.height + 28.0 * k);
                    let caja = rect((ancho - w) / 2.0, linea - h / 2.0, w, h);
                    let radio = 10.0 * k;
                    let placa = D2D1_ROUNDED_RECT { rect: caja, radiusX: radio, radiusY: radio };
                    self.pincel.SetColor(&color(TINTA, 0.82));
                    self.contexto.FillRoundedRectangle(&placa, &self.pincel);
                }
                let alfa = if e.logo.is_some() { e.opacidad } else { 1.0 };
                self.pincel.SetColor(&color(BLANCO, 0.82 * alfa));
                self.contexto.DrawTextLayout(punto, &t, &self.pincel, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
            if let Some(ui) = &e.ui {
                self.draw_ui(ui)?;
            }
            let mut base = alto - 28.0 * k;
            let mut rotulo_caja = None;
            if let Some((texto, opacidad)) = e.rotulo {
                let opacidad = opacidad.clamp(0.0, 1.0);
                let t = self.componer_texto(texto, 14.0 * k, (ancho - 80.0 * k).max(1.0))?;
                let mut m = DWRITE_TEXT_METRICS::default();
                t.GetMetrics(&mut m)?;
                let (w, h) = (m.width + 28.0 * k, m.height + 14.0 * k);
                let caja = rect((ancho - w) / 2.0, base - h, w, h);
                let pastilla = D2D1_ROUNDED_RECT { rect: caja, radiusX: h / 2.0, radiusY: h / 2.0 };
                self.pincel.SetColor(&color(TINTA, 0.82 * opacidad));
                self.contexto.FillRoundedRectangle(&pastilla, &self.pincel);
                self.pincel.SetColor(&color(BLANCO, 0.95 * opacidad));
                let punto = Vector2 { x: 40.0 * k, y: caja.top + 7.0 * k };
                self.contexto.DrawTextLayout(punto, &t, &self.pincel, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                base = caja.top - 16.0 * k;
                rotulo_caja = Some(caja);
            }
            if let Some(escala) = e.cargando {
                // 固定 4px 小圆点，位于信息条左侧并垂直居中；没有信息条时回退到底部中央。
                let centro = match rotulo_caja {
                    Some(caja) => Vector2 {
                        x: caja.left - 15.0 * k,
                        y: (caja.top + caja.bottom) / 2.0,
                    },
                    None => Vector2 { x: ancho / 2.0, y: base - 10.0 * k },
                };
                let r = 4.0 * k * escala.clamp(0.0, 1.0);
                self.pincel.SetColor(&color(CHISPA, 1.0));
                let circulo = D2D1_ELLIPSE { point: centro, radiusX: r, radiusY: r };
                self.contexto.FillEllipse(&circulo, &self.pincel);
            }
        }
        Ok(())
    }

    /// 在图片矩形内绘制固定在视口坐标的棋盘格，缩放和平移只改变裁剪矩形。
    /// 按指定透明度和缩放方式绘制一张图片。
    unsafe fn draw_photo(
        &self,
        texture: &Textura,
        (x, y, w, h): Rectangulo,
        opacity: f32,
    ) -> Result<()> {
        let opacity = opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return Ok(());
        }
        unsafe {
            let escala = w / texture.GetPixelSize().width as f64;
            let modo = if escala >= 3.0 || (escala - 1.0).abs() < 1e-6 {
                // Muy de cerca interesa ver los píxeles, y a escala 1 no hay que interpolar.
                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
            } else if escala > 1.0 {
                D2D1_INTERPOLATION_MODE_LINEAR
            } else {
                D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR
            };
            let destino = rect(x as f32, y as f32, w as f32, h as f32);
            self.contexto.DrawBitmap(texture, Some(&destino), opacity, modo, None, None);
        }
        Ok(())
    }

    unsafe fn dibujar_cuadricula(&mut self, destino: &D2D_RECT_F) -> Result<()> {
        unsafe {
            if self.cuadricula.is_none() {
                let side = CHECKER_CELL * 2;
                let mut pixeles = Vec::with_capacity((side * side * 4) as usize);
                for y in 0..side {
                    for x in 0..side {
                        let color = if ((x / CHECKER_CELL) + (y / CHECKER_CELL)) % 2 == 0 {
                            CHECKER_LIGHT
                        } else {
                            CHECKER_DARK
                        };
                        pixeles.extend_from_slice(&color);
                    }
                }
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: FORMATO_TEXTO,
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                    ..Default::default()
                };
                let bitmap = self.contexto.CreateBitmap(
                    D2D_SIZE_U { width: side, height: side },
                    Some(pixeles.as_ptr().cast()),
                    side * 4,
                    &props,
                )?;
                let brush_props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                    extendModeX: D2D1_EXTEND_MODE_WRAP,
                    extendModeY: D2D1_EXTEND_MODE_WRAP,
                    interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                };
                let brush = self.contexto.CreateBitmapBrush(&bitmap, Some(&brush_props), None)?;
                self.cuadricula = Some(brush);
            }
            let brush = self.cuadricula.as_ref().unwrap();
            self.contexto.SetTransform(&Matrix3x2::identity());
            brush.SetTransform(&Matrix3x2::identity());
            self.contexto.PushAxisAlignedClip(destino, D2D1_ANTIALIAS_MODE_ALIASED);
            self.contexto.FillRectangle(destino, brush);
            self.contexto.PopAxisAlignedClip();
        }
        Ok(())
    }

    /// Texto centrado, sin partir los renglones: el que no entra se recorta con «…».
    unsafe fn componer_texto(&self, s: &str, cuerpo: f32, ancho: f32) -> Result<IDWriteTextLayout> {
        unsafe { self.compose_text_layout(s, cuerpo, ancho, DWRITE_TEXT_ALIGNMENT_CENTER) }
    }

    /// 创建单行文本布局，可指定对齐方式。
    unsafe fn compose_text_layout(
        &self,
        s: &str,
        body: f32,
        width: f32,
        alignment: DWRITE_TEXT_ALIGNMENT,
    ) -> Result<IDWriteTextLayout> {
        if self.texto.get().is_none() {
            _ = self.texto.set(dinamico::fabrica_de_texto()?);
        }
        let texto = self.texto.get().unwrap();
        unsafe {
            let (fuente, locale) = idioma::tipografia();
            let fuente = HSTRING::from(fuente);
            let locale = HSTRING::from(locale);
            let formato = texto.CreateTextFormat(
                PCWSTR(fuente.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                body,
                PCWSTR(locale.as_ptr()),
            )?;
            formato.SetTextAlignment(alignment)?;
            formato.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if let Ok(puntos) = texto.CreateEllipsisTrimmingSign(&formato) {
                let recorte = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                _ = formato.SetTrimming(&recorte, &puntos);
            }
            let utf16: Vec<u16> = s.encode_utf16().collect();
            texto.CreateTextLayout(&utf16, &formato, width, body * 6.0)
        }
    }

    /// 获取或创建通用 UI 的单行文本布局，避免动画期间每帧重建。
    unsafe fn ui_text_layout(
        &mut self,
        text: &str,
        size: f32,
        width: f32,
        align: TextAlign,
    ) -> Result<IDWriteTextLayout> {
        let size_bits = size.to_bits();
        let width_bits = width.to_bits();
        if let Some(cached) = self.ui_texts.iter().find(|cached| {
            cached.text == text
                && cached.size_bits == size_bits
                && cached.width_bits == width_bits
                && cached.align == align
        }) {
            return Ok(cached.layout.clone());
        }
        let layout = unsafe {
            self.compose_text_layout(text, size, width, ui_text_alignment(align))?
        };
        if self.ui_texts.len() >= 64 {
            self.ui_texts.clear();
        }
        self.ui_texts.push(CachedText {
            text: text.to_string(),
            size_bits,
            width_bits,
            align,
            layout,
        });
        Ok(self.ui_texts.last().unwrap().layout.clone())
    }

    /// 执行一帧通用叠加 UI 绘制命令。
    unsafe fn draw_ui(&mut self, ui: &UiFrame) -> Result<()> {
        let opacity = ui.opacity.clamp(0.0, 1.0);
        if opacity <= 0.001 || ui.is_empty() {
            return Ok(());
        }
        for command in ui.commands {
            match command {
                UiCommand::RoundedRect { rect: command_rect, radius, fill, border } => {
                    let moved = command_rect.translated(ui.offset);
                    if moved.width <= 0.0 || moved.height <= 0.0 {
                        continue;
                    }
                    let max_radius = (moved.width.min(moved.height) * 0.5).max(0.0);
                    let radius = radius.clamp(0.0, max_radius);
                    let rounded = D2D1_ROUNDED_RECT {
                        rect: rect(moved.x, moved.y, moved.width, moved.height),
                        radiusX: radius,
                        radiusY: radius,
                    };
                    if let Some(fill) = fill {
                        if fill.a * opacity > 0.0 {
                            unsafe {
                                self.pincel.SetColor(&d2d_color(*fill, opacity));
                                self.contexto.FillRoundedRectangle(&rounded, &self.pincel);
                            }
                        }
                    }
                    if let Some(Border { color: border_color, width }) = border {
                        if *width > 0.0 && border_color.a * opacity > 0.0 {
                            unsafe {
                                self.pincel.SetColor(&d2d_color(*border_color, opacity));
                                self.contexto.DrawRoundedRectangle(
                                    &rounded,
                                    &self.pincel,
                                    *width,
                                    None,
                                );
                            }
                        }
                    }
                }
                UiCommand::Text { rect: command_rect, text, size, color, align } => {
                    let moved = command_rect.translated(ui.offset);
                    if moved.width <= 0.0
                        || moved.height <= 0.0
                        || text.is_empty()
                        || *size <= 0.0
                    {
                        continue;
                    }
                    let alpha = color.a * opacity;
                    if alpha <= 0.0 {
                        continue;
                    }
                    let layout = unsafe {
                        self.ui_text_layout(text, *size, moved.width, *align)?
                    };
                    let clip = rect(moved.x, moved.y, moved.width, moved.height);
                    unsafe {
                        self.pincel.SetColor(&d2d_color(*color, opacity));
                        self.contexto
                            .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
                        self.contexto.DrawTextLayout(
                            Vector2 { x: moved.x, y: moved.y },
                            &layout,
                            &self.pincel,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        );
                        self.contexto.PopAxisAlignedClip();
                    }
                }
                UiCommand::Pill {
                    text,
                    top,
                    max_width,
                    font_size,
                    padding_x,
                    padding_y,
                    fill,
                    text_color,
                } => {
                    if text.is_empty() || *font_size <= 0.0 || *max_width <= 0.0 {
                        continue;
                    }
                    if fill.a * opacity <= 0.0 && text_color.a * opacity <= 0.0 {
                        continue;
                    }
                    let width = (*max_width).min(self.tamano.0).max(1.0);
                    let layout =
                        unsafe { self.ui_text_layout(text, *font_size, width, TextAlign::Center)? };
                    let mut metrics = DWRITE_TEXT_METRICS::default();
                    unsafe { layout.GetMetrics(&mut metrics)? };
                    let box_w = metrics.width + *padding_x * 2.0;
                    let box_h = metrics.height + *padding_y * 2.0;
                    let x = (self.tamano.0 - box_w) / 2.0 + ui.offset.x;
                    let y = *top + ui.offset.y;
                    if box_w > 0.0 && box_h > 0.0 {
                        let caja = rect(x, y, box_w, box_h);
                        let pastilla = D2D1_ROUNDED_RECT {
                            rect: caja,
                            radiusX: box_h / 2.0,
                            radiusY: box_h / 2.0,
                        };
                        unsafe {
                            if fill.a * opacity > 0.0 {
                                self.pincel.SetColor(&d2d_color(*fill, opacity));
                                self.contexto.FillRoundedRectangle(&pastilla, &self.pincel);
                            }
                            if text_color.a * opacity > 0.0 {
                                self.pincel.SetColor(&d2d_color(*text_color, opacity));
                                let layout_x = (self.tamano.0 - width) / 2.0 + ui.offset.x;
                                self.contexto.DrawTextLayout(
                                    Vector2 { x: layout_x, y: y + *padding_y },
                                    &layout,
                                    &self.pincel,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                );
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Mismas piezas que `assets/zas-animado.svg`.
    unsafe fn dibujar_logo(
        &mut self,
        p: Pose,
        escala: f32,
        x: f32,
        y: f32,
        opacidad: f32,
    ) -> Result<()> {
        unsafe {
            if self.logo.is_none() {
                self.logo = Some((self.letra_z()?, self.letra_s()?));
            }
            let con_capa = opacidad < 1.0;
            if con_capa && self.capa_logo.is_none() {
                self.capa_logo = Some(self.contexto.CreateLayer(None)?);
            }
            let capa = self.capa_logo.clone();
            let (z, s) = self.logo.as_ref().unwrap();
            let c = &self.contexto;
            c.SetTransform(&Matrix3x2::identity());
            if let Some(capa) = con_capa.then_some(capa.as_ref()).flatten() {
                let parametros = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect(
                        x - 20.0 * escala,
                        y - 20.0 * escala,
                        386.0 * escala,
                        164.0 * escala,
                    ),
                    geometricMask: std::mem::ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: opacidad.clamp(0.0, 1.0),
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                c.PushLayer(&parametros, capa);
            }
            let alfa = if con_capa { 1.0 } else { opacidad };
            let en = |dx: f32| Matrix3x2 {
                m11: escala,
                m12: 0.0,
                m21: 0.0,
                m22: escala,
                m31: x + dx * escala,
                m32: y,
            };
            self.pincel.SetColor(&color(BLANCO, alfa));
            c.SetTransform(&en(0.0));
            c.FillGeometry(z, &self.pincel, None);
            c.DrawGeometry(s, &self.pincel, 28.0, None);

            c.SetTransform(&en(p.letra_x as f32));
            let anillo = D2D1_ELLIPSE { point: v(176.0, 62.0), radiusX: 48.0, radiusY: 48.0 };
            c.DrawEllipse(&anillo, &self.pincel, 28.0, None);
            c.DrawLine(v(224.0, 0.0), v(224.0, 124.0), &self.pincel, 28.0, None);

            // El punto entra desde fuera del dibujo: el recorte lo oculta hasta que llega.
            c.SetTransform(&en(0.0));
            c.PushAxisAlignedClip(&rect(-20.0, -20.0, 386.0, 164.0), D2D1_ANTIALIAS_MODE_ALIASED);
            self.pincel.SetColor(&color(CHISPA, alfa));
            let punto = D2D1_ELLIPSE {
                point: v(176.0 + p.punto_x as f32, 62.0),
                radiusX: 17.0 * p.punto_escala.0 as f32,
                radiusY: 17.0 * p.punto_escala.1 as f32,
            };
            c.FillEllipse(&punto, &self.pincel);
            c.PopAxisAlignedClip();
            c.SetTransform(&Matrix3x2::identity());
            if con_capa {
                c.PopLayer();
            }
        }
        Ok(())
    }

    unsafe fn letra_z(&self) -> Result<ID2D1PathGeometry> {
        unsafe {
            let g = self.contexto.GetFactory()?.CreatePathGeometry()?;
            let trazo = g.Open()?;
            trazo.BeginFigure(v(4.0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
            for (x, y) in [
                (96.0, 0.0),
                (96.0, 26.0),
                (38.0, 96.0),
                (96.0, 96.0),
                (96.0, 124.0),
                (0.0, 124.0),
                (0.0, 98.0),
                (58.0, 28.0),
                (4.0, 28.0),
            ] {
                trazo.AddLine(v(x, y));
            }
            trazo.EndFigure(D2D1_FIGURE_END_CLOSED);
            trazo.Close()?;
            Ok(g)
        }
    }

    unsafe fn letra_s(&self) -> Result<ID2D1PathGeometry> {
        // Cada curva es un cuarto de círculo de radio 24; C es la distancia de sus controles.
        const R: f32 = 24.0;
        const C: f32 = R * 0.552_284_8;
        let cuarto = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| D2D1_BEZIER_SEGMENT {
            point1: v(a.0, a.1),
            point2: v(b.0, b.1),
            point3: v(c.0, c.1),
        };
        unsafe {
            let g = self.contexto.GetFactory()?.CreatePathGeometry()?;
            let trazo = g.Open()?;
            trazo.BeginFigure(v(346.0, 14.0), D2D1_FIGURE_BEGIN_HOLLOW);
            trazo.AddLine(v(294.0, 14.0));
            let (x, y) = (294.0, 38.0); // centro de la curva de arriba, hacia la izquierda
            trazo.AddBezier(&cuarto((x - C, y - R), (x - R, y - C), (x - R, y)));
            trazo.AddBezier(&cuarto((x - R, y + C), (x - C, y + R), (x, y + R)));
            trazo.AddLine(v(318.0, 62.0));
            let (x, y) = (318.0, 86.0); // centro de la de abajo, hacia la derecha
            trazo.AddBezier(&cuarto((x + C, y - R), (x + R, y - C), (x + R, y)));
            trazo.AddBezier(&cuarto((x + R, y + C), (x + C, y + R), (x, y + R)));
            trazo.AddLine(v(262.0, 110.0));
            trazo.EndFigure(D2D1_FIGURE_END_OPEN);
            trazo.Close()?;
            Ok(g)
        }
    }
}

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}
