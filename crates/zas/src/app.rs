//! Estado del visor: qué foto se ve, cómo, y qué falta cargar.

use crate::config_errors_panel::ConfigErrorPanel;
use crate::exif_panel::{self, ExifPanel};
use crate::gpu::{Dispositivos, Escena, Gpu, Textura};
use crate::idioma::{no_se_pudo_abrir, porcentaje, textos};
use crate::image_transition;
use crate::overlay::{self, DoubleClick, Press, ViewportOverlay};
use crate::preferencias::{self, Aspecto};
use crate::prepare;
use crate::explorer_sort;
use crate::preload;
use crate::tiempos::{anotar, marcar};
use crate::ui::{Point as UiPoint, Reveal, UiFrame};
use crate::ventana::{self, Buzon};
use crate::viewport_animations::ViewportAnimations;
use crate::{adelanto, apertura, dinamico, gdi, keymap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT};
use zas_nucleo::marca::{Pose, opacidad as opacidad_marca, pose};
use zas_nucleo::{
    AlphaBackground, AlphaMode, Animacion, ArchiveScope, Cambio, Cargador, Foto, ImageSource, Galeria,
    Mapa, Orientacion, Rectangulo, SortMode, SortSpec, Vista, compose_checkerboard, encajar, nucleos,
};

/// A partir de cuándo se avisa que algo tarda. Antes sería solo ruido.
pub const PACIENCIA: Duration = Duration::from_millis(150);
/// Hasta entonces, la primera foto tiene todo el procesador: en un equipo de dos núcleos, preparar lo
/// demás la demora más de lo que tarda en hacer falta.
const EXCLUSIVA: Duration = Duration::from_millis(850);
/// Con el efecto encendido hay algo por ver al final: conviene aguantar un poco más.
const PACIENCIA_CON_EFECTO: Duration = Duration::from_millis(400);
/// Cuánto puede hacer esperar la GPU a una foto lista, si hace falta para el efecto.
const ESPERA_GPU: Duration = Duration::from_millis(250);
/// Lo mismo para el fondo traslúcido. Es mucho a propósito: mostrarla antes, opaca, haría que el
/// fondo cambie de golpe a la vista. Solo cubre a una GPU que no responde.
const ESPERA_GPU_TRASLUCIDA: Duration = Duration::from_secs(3);
const DURACION_ROTULO: Duration = Duration::from_millis(1400);
const DURACION_AVISO: Duration = Duration::from_secs(5);
const PASO_ZOOM: f64 = 1.25;
/// 缩放过渡动画时长。
const ZOOM_DURATION: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Opciones {
    pub foto: Option<ImageSource>,
    /// 首次打开 ZIP 时使用的图库范围。
    pub archive_scope: ArchiveScope,
    /// Abrir la foto en una ventana y no a pantalla completa.
    pub en_ventana: bool,
    pub tiempos: Option<PathBuf>,
    /// Duración del efecto de apertura y punto de la pantalla del que sale la foto.
    pub efecto: Option<(Duration, POINT)>,
    pub aspecto: Aspecto,
    /// Para las pruebas: hace de cuenta que la tarjeta gráfica tarda esto de más en estar lista.
    pub demora_gpu: Duration,
}

impl Opciones {
    /// La primera foto no se puede mostrar solo con GDI.
    pub fn necesita_compositor(&self) -> bool {
        self.aspecto.transparencia > 0 || self.efecto.is_some()
    }
}

/// Prepara una gráfica en otro hilo; llega como `Mensaje::Gpu`.
pub fn encargar_gpu(buzon: &Buzon, provisional: bool, demora: Duration) {
    let buzon = buzon.clone();
    std::thread::spawn(move || {
        if !provisional {
            std::thread::sleep(demora);
        }
        buzon.enviar(Mensaje::Gpu(Dispositivos::crear(provisional)));
    });
}

/// Lo que los otros hilos le cuentan a la ventana.
pub enum Mensaje {
    FotoLista,
    Carpeta(Galeria, SortMode, bool),
    /// 后台重排完成：请求编号与重排后的图库。
    Reordenada(u64, Galeria),
    Gpu(windows::core::Result<Dispositivos>),
    /// El número es el del pedido.
    Completa(u64, Result<Foto, zas_nucleo::Error>),
    /// La animación tiene un cuadro para mostrar.
    Cuadro,
}

struct Mostrada {
    ruta: ImageSource,
    /// Cuartos de vuelta que tiene `foto`.
    giro: u8,
    foto: Arc<Foto>,
    textura: Option<Textura>,
    /// 自动缩放适应状态下按最近邻放大的缓存纹理及目标尺寸。
    auto_textura: Option<((usize, usize), Textura)>,
    completa: Completa,
}

/// La versión a escala real solo se carga cuando se hace zoom.
enum Completa {
    No,
    /// 请求编号：之前的请求响应已经失效。
    Pedida(u64),
    Lista(Textura),
    Fallida,
}

pub struct App {
    hwnd: HWND,
    buzon: Buzon,
    opciones: Opciones,
    /// 当前会话使用的透明背景模式，不写入配置文件。
    alpha_mode: AlphaMode,
    /// 当前会话是否循环查看图片列表（右键菜单临时开关）。
    loop_gallery: bool,
    /// 当前会话使用的图片排序方式（右键菜单临时切换，启动时来自配置）。
    sort_mode: SortMode,
    /// 当前会话是否倒序显示图片列表（右键菜单临时切换，启动时来自配置）。
    sort_reverse: bool,
    /// 当前会话标题栏是否显示完整路径（右键菜单或快捷键临时切换）。
    title_full_path: bool,
    /// 后台重排请求编号：只接受最新一次请求的结果。
    sort_request: u64,
    /// 视口按钮与 Toast 叠加层。
    overlay: ViewportOverlay,
    /// 左上角可切换的图片信息面板。
    info_panel: ExifPanel,
    /// 右上角显示配置与快捷键错误记录的面板。
    config_errors_panel: ConfigErrorPanel,
    cargador: Cargador,
    galeria: Option<Galeria>,
    /// Movimiento pedido antes de terminar de leer la carpeta.
    movimiento_pendiente: isize,
    carpeta_leida: bool,
    /// Sentido en el que se viene avanzando: 1 o -1.
    hacia: isize,
    mostrada: Option<Mostrada>,
    /// La que se está reproduciendo, y de qué archivo es.
    animacion: Option<(ImageSource, Animacion)>,
    /// El último cuadro que se mostró, sin girar.
    cuadro: Option<Mapa>,
    /// Cuartos de vuelta que se le dieron a la foto actual. Las demás se ven como vienen.
    giro: u8,
    /// El texto y su motivo.
    error: Option<(String, zas_nucleo::Error)>,
    esperando: Option<Instant>,
    /// Cuántas veces se pidió una versión a escala real.
    pedidos: u64,
    vista: Vista,
    /// 视口临时动画：缩放过渡与图片切换淡化。
    animations: ViewportAnimations,
    tamano: (usize, usize),
    gpu: Option<Gpu>,
    gpu_pedida: bool,
    /// 开屏动画期间暂存背景，动画结束后由定时器收尾。
    vuelo_fondo: Option<([u8; 3], f32)>,
    /// Ya se encargó todo lo que podía esperar a la primera foto.
    preparado: bool,
    fallos_gpu: u32,
    /// Ya se esperó bastante a la GPU: la foto se muestra sin ella.
    sin_esperar: bool,
    /// La foto tardó y había que avisar, pero todavía no hay con qué mostrar el fondo traslúcido.
    aviso_pendiente: bool,
    /// La ventana deja ver lo que hay detrás donde no se pinta nada.
    transparente: bool,
    /// Falta borrar lo que GDI haya dejado debajo del compositor.
    por_vaciar: bool,
    /// Texto y momento en que se va.
    rotulo: Option<(String, Instant)>,
    /// 底部提示条的淡入淡出。
    rotulo_reveal: Reveal,
    /// 加载圆点的进入/退出缩放过渡。
    loading_reveal: Reveal,
    bienvenida: Option<Instant>,
    visible: bool,
    /// Windows ya la muestra, pero todavía no se ve: se está pintando la foto.
    tapada: bool,
}

impl App {
    /// `gpu_pedida`: ya se encargó la provisional.
    pub fn nueva(
        hwnd: HWND,
        buzon: Buzon,
        cargador: Cargador,
        opciones: Opciones,
        gpu_pedida: bool,
    ) -> Self {
        let tamano = ventana::tamano(hwnd);
        let mut config_errors = preferencias::errores_config().to_vec();
        config_errors.extend_from_slice(keymap::errors());
        Self {
            hwnd,
            buzon,
            opciones,
            alpha_mode: AlphaMode::Checkerboard,
            loop_gallery: preferencias::loop_gallery(),
            sort_mode: preferencias::sort_mode(),
            sort_reverse: preferencias::sort_reverse(),
            title_full_path: preferencias::title_full_path(),
            sort_request: 0,
            overlay: ViewportOverlay::new(),
            info_panel: ExifPanel::new(),
            config_errors_panel: ConfigErrorPanel::new(config_errors),
            cargador,
            galeria: None,
            movimiento_pendiente: 0,
            carpeta_leida: false,
            hacia: 1,
            mostrada: None,
            animacion: None,
            cuadro: None,
            giro: 0,
            error: None,
            esperando: None,
            pedidos: 0,
            vista: Vista::nueva(tamano, (1, 1)),
            animations: ViewportAnimations::new(),
            tamano,
            gpu: None,
            gpu_pedida,
            vuelo_fondo: None,
            fallos_gpu: 0,
            sin_esperar: false,
            aviso_pendiente: false,
            transparente: false,
            por_vaciar: true,
            preparado: false,
            rotulo: None,
            rotulo_reveal: Reveal::new(UiPoint::ZERO),
            loading_reveal: Reveal::new(UiPoint::ZERO),
            bienvenida: None,
            visible: false,
            tapada: false,
        }
    }

    pub fn empezar(&mut self) {
        if let Some(foto) = self.opciones.foto.clone() {
            // Si la foto va por GDI, se pinta a medida que sale. El compositor la necesita entera.
            self.tapada =
                !self.opciones.necesita_compositor() && ventana::mostrar_tapada(self.hwnd);
            marcar("tapada");
            adelanto::empezar(self.tapada.then_some((self.hwnd, self.tamano)));
            self.abrir_ruta(foto, self.opciones.archive_scope);
            adelanto::estrenar();
        } else {
            adelanto::empezar(None);
            self.mostrar_ventana();
            self.preparar_lo_demas();
        }
    }

    /// Pedido explícito desde el diálogo o al soltar un archivo, nunca en el arranque.
    pub fn abrir(&mut self, ruta: ImageSource, archive_scope: ArchiveScope) {
        if self.galeria.is_some()
            && self.cargador.revalidar(&ruta)
            && let Some(m) = self.mostrada.as_mut().filter(|m| m.ruta == ruta)
        {
            // Se descartan también la textura a escala real y su pedido si seguía en curso.
            m.completa = Completa::No;
            if m.foto.animada {
                self.mostrada = None;
                self.animar();
            }
        }
        self.abrir_ruta(ruta, archive_scope);
    }

    fn abrir_ruta(&mut self, ruta: ImageSource, archive_scope: ArchiveScope) {
        self.animations.reset();
        self.bienvenida = None;
        self.movimiento_pendiente = 0;
        self.carpeta_leida = false;
        self.hacia = 1;
        self.giro = 0;
        // 打开新路径后，之前发出的后台重排结果都失效。
        self.sort_request = self.sort_request.wrapping_add(1);
        self.galeria = Some(Galeria::with_zip_scope(ruta, archive_scope));
        self.pedir();
        self.update_buttons(Instant::now());
        // Con la ventana ya abierta no hay primer cuadro que cuidar.
        if self.visible {
            self.leer_carpeta();
        }
    }

    pub fn en_bienvenida(&self) -> bool {
        self.galeria.is_none()
    }

    /// 当前图片来源；欢迎页还没有图片时返回 `None`。
    pub fn current_source(&self) -> Option<&ImageSource> {
        self.galeria.as_ref().map(|g| g.actual())
    }

    /// Color y opacidad del fondo. La bienvenida es siempre la de la marca.
    fn fondo(&self) -> ([u8; 3], f32) {
        let a = if self.en_bienvenida() { Aspecto::default() } else { self.opciones.aspecto };
        (a.color, 1.0 - a.transparencia as f32 / 100.0)
    }

    fn necesita_compositor(&self) -> bool {
        self.opciones.aspecto.transparencia > 0 || (!self.visible && self.opciones.efecto.is_some())
    }

    pub fn aspecto(&self) -> Aspecto {
        self.opciones.aspecto
    }

    pub fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn alpha_background(&self) -> AlphaBackground {
        AlphaBackground::new(self.alpha_mode, self.opciones.aspecto.color)
    }

    pub fn cambiar_alpha_mode(&mut self, mode: AlphaMode) {
        if self.alpha_mode == mode {
            return;
        }
        self.alpha_mode = mode;
        self.animations.cancel_transition();
        if let Some(gpu) = &mut self.gpu {
            gpu.clear_texture_cache();
        }
        if self.galeria.is_some() {
            if let Some(m) = &mut self.mostrada {
                m.completa = Completa::No;
            }
            self.animacion = None;
            self.cuadro = None;
            self.pedir();
            self.completar();
        }
        self.pintar();
    }

    pub fn cambiar_aspecto(&mut self, nuevo: Aspecto) {
        let antes = std::mem::replace(&mut self.opciones.aspecto, nuevo);
        ventana::aplicar_fondo_titulo(self.hwnd, nuevo.color);
        if self.gpu.as_ref().is_some_and(|g| !g.es_compuesta()) && self.necesita_compositor() {
            // La actual sigue pintando hasta que llegue la que sale por el compositor.
            self.pedir_otra_gpu();
        }
        if antes.color != nuevo.color
            && self.alpha_mode == AlphaMode::BackgroundColor
            && self.galeria.is_some()
        {
            // 使用背景颜色模式时，图片中的透明部分需要按新颜色重新合成。
            self.animations.cancel_transition();
            if let Some(gpu) = &mut self.gpu {
                gpu.clear_texture_cache();
            }
            if let Some(m) = &mut self.mostrada {
                m.completa = Completa::No;
            }
            self.animacion = None;
            self.cuadro = None;
            self.pedir();
            self.completar();
        }
        self.pintar();
    }

    // --- Carga ---------------------------------------------------------------------------------

    fn pedir(&mut self) {
        let Some(g) = &self.galeria else { return };
        // 提前显示文件名，避免解码较慢时窗口先出现却没有标题。
        ventana::titular(self.hwnd, g.actual(), self.title_full_path);
        self.encargar();
        self.esperando = Some(Instant::now());
        self.error = None;
        self.refresh_info_panel();
        self.revisar();
        if self.esperando.is_some() {
            let con_efecto = !self.visible && self.opciones.efecto.is_some();
            let paciencia = if con_efecto { PACIENCIA_CON_EFECTO } else { PACIENCIA };
            ventana::temporizar(self.hwnd, ventana::T_ESPERA, paciencia);
        }
    }

    /// Le dice al cargador qué fotos hacen falta, y cómo.
    fn encargar(&self) {
        let Some(g) = &self.galeria else { return };
        self.cargador.pedir_con_fondo(
            g.cercanas(self.hacia),
            self.tamano,
            self.alpha_background(),
            self.giro,
        );
    }

    /// Muestra la foto actual si ya terminó de cargar.
    fn revisar(&mut self) {
        let Some(g) = &self.galeria else { return };
        let ruta = g.actual();
        let Some(resultado) = self.cargador.obtener(ruta) else { return };
        match resultado {
            Ok(foto) => {
                let misma = self.mostrada.as_ref().is_some_and(|m| {
                    &m.ruta == ruta && m.giro == self.giro && m.foto.original == foto.original
                });
                if misma && self.mostrada.as_ref().is_some_and(|m| Arc::ptr_eq(&m.foto, &foto)) {
                    self.esperando = None;
                    // Pudo cancelarse mientras se miraba otra.
                    self.completar();
                    return;
                }
                let ruta = ruta.clone();
                // 新图真正到来时，先记录当前旧图实际显示的纹理与位置，作为淡入底层。
                let (previous, recycled) = if !misma && self.visible {
                    let vista = self.vista;
                    let window = self.tamano;
                    let mut recycled = None;
                    let previous =
                        if let (Some(old), Some(gpu)) = (&mut self.mostrada, &mut self.gpu) {
                            if old.textura.is_none() {
                                old.textura = gpu
                                    .take_cached_texture(&old.ruta.cache_key(), &old.foto)
                                    .or_else(|| gpu.subir(&old.foto.mapa).ok());
                            }
                            // 主纹理未旋转且不是动图时，淡出后可直接放回缓存复用。
                            if old.giro == 0 && !old.foto.animada {
                                if let Some(textura) = old.textura.as_ref() {
                                    recycled = Some((
                                        old.ruta.cache_key(),
                                        old.foto.clone(),
                                        textura.clone(),
                                    ));
                                }
                            }
                            displayed_layer(old, &vista, window, gpu)
                                .map(|(textura, rect)| (textura.clone(), rect))
                        } else {
                            None
                        };
                    (previous, recycled)
                } else {
                    (None, None)
                };
                if !misma {
                    self.animations.cancel_zoom();
                    self.vista = Vista::nueva_con_auto(
                        self.tamano,
                        foto.original,
                        preferencias::auto_zoom_threshold() as f64,
                    );
                    ventana::titular(self.hwnd, &ruta, self.title_full_path);
                }
                // Si solo cambió el tamaño de la ventana, la versión completa sigue sirviendo.
                let completa = match self.mostrada.take() {
                    Some(m) if misma => m.completa,
                    _ => Completa::No,
                };
                self.mostrada = Some(Mostrada {
                    ruta,
                    giro: self.giro,
                    foto,
                    textura: None,
                    auto_textura: None,
                    completa,
                });
                if misma || image_transition::duration().is_zero() {
                    self.animations.cancel_transition();
                } else if let Some(previous) = previous {
                    self.animations.start_transition(previous, recycled);
                } else {
                    self.animations.cancel_transition();
                }
                self.error = None;
                self.refresh_info_panel();
                if misma {
                    // Si se reabrió ampliada, conservar el encuadre y renovar la escala real.
                    self.completar();
                }
            }
            Err(e) => {
                self.error = Some((no_se_pudo_abrir(ruta, &e), e));
                self.mostrada = None;
                self.animations.reset();
                ventana::titular(self.hwnd, ruta, self.title_full_path);
                self.refresh_info_panel();
            }
        }
        self.esperando = None;
        self.presentar();
        if !self.animations.has_transition() {
            self.schedule_texture_preload();
        }
    }

    pub fn recibir(&mut self, m: Mensaje) {
        match m {
            Mensaje::FotoLista => self.revisar(),
            Mensaje::Carpeta(g, sort_mode, sort_reverse) => {
                // Pudo abrirse otra foto mientras se leía la carpeta.
                if self.galeria.as_ref().is_some_and(|a| a.actual() == g.actual()) {
                    // 读取期间用户可能已在右键菜单切换过排序，按当前选择重排。
                    let reordered = sort_mode != self.sort_mode || sort_reverse != self.sort_reverse;
                    self.galeria = Some(g);
                    self.carpeta_leida = true;
                    // 文件夹读取结果已经替换图库，此前基于占位图库的重排请求全部失效。
                    self.sort_request = self.sort_request.wrapping_add(1);
                    let pasos = std::mem::take(&mut self.movimiento_pendiente);
                    if pasos != 0 {
                        self.mover(pasos, false);
                    } else {
                        self.encargar();
                        if reordered {
                            self.tras_mover(false);
                        }
                    }
                    self.update_buttons(Instant::now());
                    if reordered {
                        // 等后台重排完成后再按新顺序预热相邻纹理。
                        self.reapply_sort();
                    } else {
                        self.schedule_texture_preload();
                    }
                    self.pintar();
                }
            }
            Mensaje::Reordenada(request, mut g) => {
                if request != self.sort_request {
                    return;
                }
                // 重排期间用户可能已切换图片，应用结果时保留当前图片。
                let Some(current) = self.galeria.as_ref().map(|a| a.actual().clone())
                else {
                    return;
                };
                if !g.select_source(&current) {
                    return;
                }
                self.galeria = Some(g);
                self.tras_mover(false);
                self.schedule_texture_preload();
            }
            Mensaje::Gpu(r) => {
                self.gpu_pedida = false;
                let compuesta = self.necesita_compositor();
                let habia = self.gpu.is_some();
                let lista = r.and_then(|d| match &mut self.gpu {
                    Some(g) if g.es_compuesta() => g.relevar(d, self.tamano).map(|_| None),
                    _ => Gpu::nueva(d, self.hwnd, self.tamano, compuesta).map(Some),
                });
                match lista {
                    Ok(nueva) => {
                        let nueva_opaca = nueva.as_ref().is_some_and(|g| !g.es_compuesta());
                        if compuesta && nueva_opaca && self.fondo().1 < 1.0 && self.visible {
                            self.rotular(textos().sin_translucido.into());
                        }
                        let _anterior = nueva.and_then(|g| self.gpu.replace(g));
                        marcar("gpu");
                        if habia {
                            // Se suelta después de pintar con la nueva, para que no se note.
                            self.soltar_texturas();
                            self.completar();
                            self.pintar();
                        }
                        if self.en_bienvenida() {
                            self.bienvenida = Some(Instant::now());
                        }
                    }
                    Err(e) => {
                        ventana::registrar(&format!("sin GPU: {e}"));
                    }
                }
                self.avanzar(); // si se había perdido, la animación quedó esperando
                self.avisar_espera();
                self.presentar();
                if !self.animations.has_transition() {
                    self.schedule_texture_preload();
                }
            }
            Mensaje::Completa(pedido, r) => {
                let (Some(m), Some(gpu)) = (&mut self.mostrada, &self.gpu) else { return };
                if !matches!(m.completa, Completa::Pedida(p) if p == pedido) {
                    return;
                }
                m.completa = match r {
                    Err(zas_nucleo::Error::Cancelada) => Completa::No,
                    r => r
                        .ok()
                        .and_then(|f| gpu.subir(&f.mapa).ok())
                        .map_or(Completa::Fallida, Completa::Lista),
                };
                self.completar();
                self.pintar();
            }
            Mensaje::Cuadro => self.avanzar(),
        }
    }

    /// Arranca o suelta la animación, según la foto que se ve.
    fn animar(&mut self) {
        if self.animations.has_transition() {
            // 淡入期间旧动图停在当前帧，新动图等淡入完成后再开始播放。
            let current = self.mostrada.as_ref().map(|m| &m.ruta);
            if self.animacion.as_ref().is_some_and(|a| Some(&a.0) != current) {
                self.animacion = None;
                self.cuadro = None;
            }
            return;
        }
        let ruta = self.mostrada.as_ref().filter(|m| m.foto.animada).map(|m| &m.ruta);
        if self.animacion.as_ref().map(|a| &a.0) == ruta {
            return;
        }
        self.cuadro = None;
        self.animacion = ruta.cloned().map(|ruta| {
            let buzon = self.buzon.clone();
            let avisar = move || buzon.enviar(Mensaje::Cuadro);
            let repetir = preferencias::repeat_animation().option();
            (
                ruta.clone(),
                Animacion::new_image_with_background(
                    ruta,
                    self.alpha_background(),
                    repetir,
                    avisar,
                ),
            )
        });
    }

    /// Pone el cuadro que toca. Minimizada no lo toma, y así la animación queda en pausa.
    fn avanzar(&mut self) {
        if ventana::tamano(self.hwnd).0 == 0 {
            return;
        }
        let (Some((ruta, a)), Some(m), Some(gpu)) =
            (&self.animacion, &mut self.mostrada, &self.gpu)
        else {
            return;
        };
        // El aviso pudo ser de una animación anterior, que ya no está.
        if m.ruta == *ruta
            && let Some(cambio) = a.tomar(&mut self.cuadro)
            && let Some(cuadro) = &self.cuadro
        {
            let retocada = match (&m.completa, cambio) {
                (Completa::Lista(t), Cambio::Parte { x, y, ancho, alto }) if m.giro == 0 => {
                    gpu.retocar(t, cuadro, (x, y, ancho, alto)).is_ok()
                }
                _ => false,
            };
            if !retocada {
                // 局部更新失败时旧纹理已不完整，必须重新上传完整画面。
                m.completa =
                    subir_girado(gpu, cuadro, m.giro).map_or(Completa::No, Completa::Lista);
            }
            m.auto_textura = None;
            self.pintar();
        }
    }

    fn pedir_gpu(&mut self) {
        if self.gpu.as_ref().is_none_or(Gpu::es_provisional) {
            self.pedir_otra_gpu();
        }
    }

    fn pedir_otra_gpu(&mut self) {
        if self.gpu_pedida || self.fallos_gpu >= 3 {
            return;
        }
        self.gpu_pedida = true;
        encargar_gpu(&self.buzon, false, self.opciones.demora_gpu);
    }

    fn leer_carpeta(&self) {
        let Some(g) = &self.galeria else { return };
        let actual = g.actual().clone();
        let zip = actual
            .zip_parts()
            .map(|(a, e)| (a.to_path_buf(), e.to_string()));
        let scope = g.zip_scope().unwrap_or_default();
        let buzon = self.buzon.clone();
        let (sort_mode, sort_reverse) = (self.sort_mode, self.sort_reverse);
        std::thread::spawn(move || {
            let galeria = if let Some((archivo, entrada)) = zip {
                // 压缩包内没有资源管理器属性，Explorer 模式回退为包内路径自然排序。
                let modo = match sort_mode {
                    SortMode::Explorer => SortMode::Default,
                    otro => otro,
                };
                let sort_spec = SortSpec::for_mode(modo, sort_reverse);
                Galeria::from_zip_with_sort(&archivo, &entrada, scope, &sort_spec)
            } else {
                let folder = actual
                    .disk_path()
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default();
                let sort_spec = explorer_sort::build_sort_spec(&folder, sort_mode, sort_reverse);
                Galeria::from_folder_with_sort(actual.disk_path(), &sort_spec)
            };
            buzon.enviar(Mensaje::Carpeta(galeria, sort_mode, sort_reverse));
        });
    }

    /// 会话内切换压缩包图库范围（当前目录 / 整包），不重新解析或解压当前图片。
    pub fn toggle_zip_scope(&mut self) {
        let Some(g) = self.galeria.as_ref() else { return };
        let Some(scope) = g.zip_scope() else { return };
        let (archivo, entrada) = g
            .actual()
            .zip_parts()
            .map(|(a, e)| (a.to_path_buf(), e.to_string()))
            .unwrap_or_else(|| (g.current_source().disk_path().to_path_buf(), String::new()));
        let nuevo = match scope {
            ArchiveScope::Folder => ArchiveScope::Archive,
            ArchiveScope::Archive => ArchiveScope::Folder,
        };
        self.sort_request = self.sort_request.wrapping_add(1);
        let request_sort = self.sort_request;
        let buzon = self.buzon.clone();
        let (sort_mode, sort_reverse) = (self.sort_mode, self.sort_reverse);
        std::thread::spawn(move || {
            let modo = match sort_mode {
                SortMode::Explorer => SortMode::Default,
                otro => otro,
            };
            let sort_spec = SortSpec::for_mode(modo, sort_reverse);
            let g = Galeria::from_zip_with_sort(&archivo, &entrada, nuevo, &sort_spec);
            buzon.enviar(Mensaje::Reordenada(request_sort, g));
        });
    }

    /// Pide la versión a escala real, si se está mirando ampliada y todavía falta.
    fn completar(&mut self) {
        if self.vista.esta_ajustada() {
            return;
        }
        let (Some(m), Some(gpu)) = (&mut self.mostrada, &self.gpu) else { return };
        // Puede seguir a la vista la anterior, mientras carga otra.
        if self.galeria.as_ref().is_none_or(|g| &m.ruta != g.actual()) || m.giro != self.giro {
            return;
        }
        let entera = (m.foto.mapa.ancho, m.foto.mapa.alto) == m.foto.original;
        // Los cuadros de una animación ya vienen a escala real.
        if entera || m.foto.animada || !matches!(m.completa, Completa::No) {
            return;
        }
        self.pedidos += 1;
        let (pedido, buzon) = (self.pedidos, self.buzon.clone());
        m.completa = Completa::Pedida(pedido);
        self.cargador.completa(m.ruta.clone(), gpu.max_lado(), move |r| {
            buzon.enviar(Mensaje::Completa(pedido, r))
        });
    }

    // --- Acciones ------------------------------------------------------------------------------

    /// `repetida`: la tecla sigue apretada. En ese caso no se saltea ninguna foto.
    pub fn mover(&mut self, pasos: isize, repetida: bool) {
        if repetida && self.esperando.is_some() {
            return;
        }
        if !self.carpeta_leida {
            self.movimiento_pendiente = pasos;
            return;
        }
        self.hacia = pasos.signum();
        let movio =
            self.galeria.as_mut().is_some_and(|g| g.move_by(pasos, self.loop_gallery));
        self.tras_mover(movio);
    }

    pub fn loop_gallery(&self) -> bool {
        self.loop_gallery
    }

    pub fn title_full_path(&self) -> bool {
        self.title_full_path
    }

    /// 当前会话切换标题栏文件名与完整路径，并立即刷新窗口标题。
    pub fn toggle_title_full_path(&mut self) {
        self.title_full_path = !self.title_full_path;
        if let Some(source) = self.current_source().cloned() {
            ventana::titular(self.hwnd, &source, self.title_full_path);
        }
    }

    /// 右键菜单切换“准备第一张照片”计划任务，并提示操作结果。
    pub fn toggle_prepare_first_photo(&mut self) {
        let enabled = !preferencias::prepare_first_photo();
        let applied = prepare::set_enabled(enabled) && preferencias::save_prepare_first_photo(enabled);
        self.rotular(match (applied, enabled) {
            (true, true) => textos().prepare_enabled.into(),
            (true, false) => textos().prepare_disabled.into(),
            (false, _) => textos().prepare_failed.into(),
        });
        self.pintar();
    }

    pub fn toggle_gallery_loop(&mut self) {
        self.loop_gallery = !self.loop_gallery;
        let now = Instant::now();
        self.update_buttons(now);
        self.schedule_texture_preload();
        self.pintar();
    }

    pub fn sort_mode(&self) -> SortMode {
        self.sort_mode
    }

    pub fn sort_reverse(&self) -> bool {
        self.sort_reverse
    }

    /// 当前图库是否来自压缩包；`Some(true)` 表示整包范围。
    pub fn zip_mode(&self) -> Option<bool> {
        let g = self.galeria.as_ref()?;
        g.zip_scope().map(|scope| scope == ArchiveScope::Archive)
    }

    /// 右键菜单临时切换当前会话的排序方式，并立即重排当前图库。
    pub fn set_sort_mode(&mut self, mode: SortMode) {
        if self.sort_mode == mode {
            return;
        }
        self.sort_mode = mode;
        self.reapply_sort();
    }

    /// 右键菜单临时切换当前会话的倒序开关，并立即重排当前图库。
    pub fn toggle_sort_reverse(&mut self) {
        self.sort_reverse = !self.sort_reverse;
        self.reapply_sort();
    }

    /// 在后台按当前排序设置重排图库，完成后回主线程应用，避免阻塞界面。
    fn reapply_sort(&mut self) {
        let Some(g) = self.galeria.as_ref() else { return };
        let folder = g
            .current_source()
            .disk_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        self.sort_request = self.sort_request.wrapping_add(1);
        let request = self.sort_request;
        let mut g = g.clone();
        let (sort_mode, sort_reverse) = (self.sort_mode, self.sort_reverse);
        let buzon = self.buzon.clone();
        let is_zip = g.is_zip();
        std::thread::spawn(move || {
            let sort_spec = if is_zip {
                let modo = match sort_mode {
                    SortMode::Explorer => SortMode::Default,
                    otro => otro,
                };
                SortSpec::for_mode(modo, sort_reverse)
            } else {
                explorer_sort::build_sort_spec(&folder, sort_mode, sort_reverse)
            };
            g.reorder(&sort_spec);
            buzon.enviar(Mensaje::Reordenada(request, g));
        });
    }

    /// 信息面板是否处于显示状态（含正在退出淡出的瞬间由 `is_visible` 区分）。
    pub fn info_visible(&self) -> bool {
        self.info_panel.is_visible()
    }

    /// 是否存在配置或快捷键错误。
    pub fn has_config_errors(&self) -> bool {
        self.config_errors_panel.has_errors()
    }

    /// 配置错误面板是否处于显示状态。
    pub fn config_errors_visible(&self) -> bool {
        self.config_errors_panel.is_visible()
    }

    /// 右键菜单切换右上角配置错误面板。
    pub fn toggle_config_errors_panel(&mut self) {
        if !self.config_errors_panel.has_errors() {
            return;
        }
        let now = Instant::now();
        if self.config_errors_panel.is_visible() {
            self.config_errors_panel.hide(now, true);
        } else {
            self.config_errors_panel.show(now);
        }
        self.pintar();
    }

    /// 快捷键或右键菜单切换左上角图片信息面板。
    pub fn toggle_info_panel(&mut self) {
        if self.en_bienvenida() {
            return;
        }
        let now = Instant::now();
        if self.info_panel.is_visible() {
            self.info_panel.hide(now, true);
        } else {
            self.info_panel.show(now);
            self.refresh_info_panel();
        }
        self.pintar();
    }

    /// 按当前图片和语言重新生成面板内容；面板未显示时跳过文件读取与 EXIF 解析。
    fn refresh_info_panel(&mut self) {
        if !self.info_panel.is_visible() {
            return;
        }
        let Some(ruta) = self.galeria.as_ref().map(|g| g.actual().clone()) else {
            return;
        };
        let (dimensiones, mapa) = match self.mostrada.as_ref().filter(|m| m.ruta == ruta) {
            Some(m) => (Some(m.foto.original), Some(&m.foto.mapa)),
            None => (None, None),
        };
        let content = exif_panel::load_content(&ruta, dimensiones, mapa);
        self.info_panel.set_content(content);
    }

    /// 更新鼠标在客户区的位置，并驱动按钮显隐动画。
    pub fn set_pointer(&mut self, position: Option<(f32, f32)>) {
        if self.overlay.set_pointer(position, Instant::now()) {
            self.pintar();
        }
    }

    /// 点击落在可用按钮命中区域时切换图片，返回是否消费了这次点击。
    pub fn click_button(&mut self, point: (f64, f64)) -> bool {
        if self.en_bienvenida() || self.gpu.is_none() {
            return false;
        }
        let point = UiPoint::new(point.0 as f32, point.1 as f32);
        match self.overlay.press(point, Instant::now()) {
            Some(press) => {
                self.apply_button_press(press);
                true
            }
            None => false,
        }
    }

    fn apply_button_press(&mut self, press: Press) {
        let steps = match press {
            Press::Previous => -1,
            Press::Next => 1,
        };
        if self.can_move(steps) {
            self.mover(steps, false);
        } else {
            let t = textos();
            let message = if steps < 0 { t.at_first_image } else { t.at_last_image };
            self.show_toast(message);
        }
    }

    /// 在视口中央上方显示一条 Toast 提示。
    fn show_toast(&mut self, message: &str) {
        self.overlay.show_toast(message, Instant::now());
        ventana::temporizar(self.hwnd, ventana::T_TOAST, overlay::toast_duration());
        self.pintar();
    }

    /// 松开左键或鼠标离开时清除按钮按下状态。
    pub fn release_button_press(&mut self) {
        if self.overlay.release() {
            self.pintar();
        }
    }

    /// 双击落在按钮上时按一次点击处理；若第一次点击后按钮已隐藏，也吞掉这次双击，避免误触双击快捷键。
    pub fn double_click_button(&mut self, point: (f64, f64)) -> bool {
        let point = UiPoint::new(point.0 as f32, point.1 as f32);
        match self.overlay.double_click(point, Instant::now()) {
            Some(DoubleClick::Press(press)) => {
                self.apply_button_press(press);
                true
            }
            Some(DoubleClick::Consumed) => true,
            None => false,
        }
    }

    fn can_move(&self, steps: isize) -> bool {
        self.galeria.as_ref().is_some_and(|g| g.can_move(steps, self.loop_gallery))
    }

    /// 把窗口几何和可用状态作为抽象数据交给叠加层中的按钮组件，返回是否需要重绘。
    fn update_buttons(&mut self, now: Instant) -> bool {
        let enabled = self.galeria.as_ref().is_some_and(|g| g.posicion().1 > 1);
        self.overlay.update_layout(self.tamano, ventana::densidad(self.hwnd), enabled, now)
    }

    pub fn ir_al_extremo(&mut self, final_: bool) {
        self.hacia = if final_ { -1 } else { 1 };
        let movio = self.galeria.as_mut().is_some_and(|g| g.ir_al_extremo(final_));
        self.tras_mover(movio);
    }

    /// 安排一次低优先级纹理预热；当前正处于切换淡化或窗口未显示时跳过。
    fn schedule_texture_preload(&self) {
        self.schedule_texture_preload_ready(
            self.visible && self.gpu.is_some() && self.galeria.is_some(),
        );
    }

    fn schedule_texture_preload_ready(&self, ready: bool) {
        preload::schedule(self.hwnd, ready);
    }

    /// 执行一次 GPU 纹理预热，并在仍需继续时重新安排。
    fn preload_texture(&mut self) {
        let again = preload::run(
            self.visible,
            self.esperando.is_some(),
            self.animations.has_transition(),
            self.hacia,
            self.loop_gallery,
            self.galeria.as_ref(),
            &self.cargador,
            self.gpu.as_mut(),
        );
        if again {
            self.schedule_texture_preload_ready(true);
        }
    }

    /// 切换图片后更新信息条、结束旧的交叉淡化并请求新图。
    fn tras_mover(&mut self, movio: bool) {
        let Some(g) = &self.galeria else { return };
        let (n, total) = g.posicion();
        self.rotular(format!("{}  ·  {n} / {total}", g.actual().file_name()));
        if movio {
            self.animations.cancel_zoom();
            // 连续切换时直接结束上一轮淡化，以当前目标图片作为下一次淡入的起点。
            self.animations.cancel_transition();
            self.giro = 0;
            self.pedir();
        }
        self.update_buttons(Instant::now());
        self.pintar();
    }

    /// Un cuarto de vuelta en el sentido de las agujas del reloj. Solo para verla: el archivo no cambia.
    pub fn girar(&mut self) {
        let Some(g) = &self.galeria else { return };
        if self.error.is_some() {
            return;
        }
        self.giro = (self.giro + 1) % 4;
        self.animations.cancel_transition();
        if let Some(m) = self.mostrada.as_mut().filter(|m| &m.ruta == g.actual()) {
            // Se gira ya mismo lo que está a la vista; la versión a la medida justa llega enseguida.
            let vueltas = (self.giro + 4 - m.giro) % 4;
            let o = Orientacion::NORMAL.girar(vueltas);
            m.foto = Arc::new(Foto {
                mapa: o.copiar(&m.foto.mapa, nucleos()),
                original: o.dimensiones(m.foto.original.0, m.foto.original.1),
                ..*m.foto
            });
            m.giro = self.giro;
            m.textura = None;
            m.auto_textura = None;
            let cuadro = self.cuadro.as_ref().filter(|_| m.foto.animada).zip(self.gpu.as_ref());
            m.completa = cuadro
                .and_then(|(c, gpu)| subir_girado(gpu, c, m.giro))
                .map_or(Completa::No, Completa::Lista);
            self.animations.cancel_zoom();
            self.vista = Vista::nueva_con_auto(
                self.tamano,
                m.foto.original,
                preferencias::auto_zoom_threshold() as f64,
            );
        }
        self.pedir();
        self.pintar();
    }

    pub fn zoom(&mut self, pasos: f64, punto: Option<(f64, f64)>) {
        if self.mostrada.is_none() {
            return;
        }
        let center = (self.tamano.0 as f64 / 2.0, self.tamano.1 as f64 / 2.0);
        let anchor = punto.unwrap_or(center);
        let base = self.animations.zoom_target_or(self.vista);
        let scale = base.escala() * PASO_ZOOM.powf(pasos);
        let mut target = base;
        target.escalar_en(anchor, scale);
        self.start_zoom_animation(target);
    }

    pub fn escala_real(&mut self, punto: Option<(f64, f64)>) {
        self.escalar(1.0, punto);
    }

    pub fn alternar_escala(&mut self, punto: Option<(f64, f64)>) {
        let centro = (self.tamano.0 as f64 / 2.0, self.tamano.1 as f64 / 2.0);
        let anchor = punto.unwrap_or(centro);
        if self.vista.esta_ajustada() {
            self.escala_real(Some(anchor))
        } else {
            self.ajustar()
        }
    }

    pub fn ajustar(&mut self) {
        if self.mostrada.is_none() {
            return;
        }
        let mut target = self.vista;
        target.ajustar();
        self.start_zoom_animation(target);
    }

    fn escalar(&mut self, escala: f64, punto: Option<(f64, f64)>) {
        if self.mostrada.is_none() {
            return;
        }
        let centro = (self.tamano.0 as f64 / 2.0, self.tamano.1 as f64 / 2.0);
        let anchor = punto.unwrap_or(centro);
        let mut target = self.vista;
        target.escalar_en(anchor, escala);
        self.start_zoom_animation(target);
    }

    /// 开始缩放过渡；没有 GPU 或窗口不可见时直接跳到目标视图。
    fn start_zoom_animation(&mut self, target: Vista) {
        self.animations.cancel_transition();
        if !preferencias::zoom_animation()
            || !self.visible
            || self.gpu.is_none()
            || ventana::tamano(self.hwnd).0 == 0
        {
            self.animations.cancel_zoom();
            self.vista = target;
            self.completar();
            self.rotular(porcentaje(self.vista.escala()));
            self.pintar();
            return;
        }
        if self.vista == target
            || (self.vista.escala() == target.escala()
                && self.vista.rectangulo() == target.rectangulo())
        {
            self.animations.cancel_zoom();
            self.vista = target;
            self.rotular(porcentaje(self.vista.escala()));
            self.pintar();
            return;
        }
        self.animations.start_zoom(self.vista, target, Instant::now(), ZOOM_DURATION);
        self.rotular(porcentaje(target.escala()));
        self.pintar();
    }

    /// 按当前时间推进缩放过渡动画，并在动画结束后停在目标视图。
    fn advance_zoom_animation(&mut self) {
        if let Some(vista) = self.animations.advance_zoom(Instant::now()) {
            self.vista = vista;
            self.completar();
        }
    }

    pub fn cae_en_la_foto(&self, punto: (f64, f64)) -> bool {
        self.mostrada.is_some() && self.vista.cae_en_la_foto(punto)
    }

    /// `true` si hay algo que arrastrar.
    pub fn arrastrable(&self) -> bool {
        if self.mostrada.is_none() {
            return false;
        }
        let (_, _, width, height) = self.vista.rectangulo();
        width > self.tamano.0 as f64 + 0.5 || height > self.tamano.1 as f64 + 0.5
    }

    pub fn arrastrar(&mut self, dx: i32, dy: i32) {
        self.animations.reset();
        self.vista.arrastrar(dx as f64, dy as f64);
        match &self.gpu {
            Some(g) => g.repintar(),
            None => ventana::repintar(self.hwnd),
        }
    }

    pub fn rotular(&mut self, texto: String) {
        self.rotular_por(texto, DURACION_ROTULO);
    }

    /// 当前动画是否重复播放；图片未动或尚未识别时返回 None。
    pub fn repite(&self) -> Option<bool> {
        self.animacion.as_ref()?.1.repite()
    }

    /// 切换当前会话的动画重复状态，不写回 config.toml。
    pub fn alternar_repeticion(&mut self) {
        let Some((_, a)) = &self.animacion else { return };
        a.alternar_repeticion();
        let texto = match a.repite() {
            Some(true) => textos().repite_si,
            _ => textos().repite_no,
        };
        self.rotular(texto.into());
        self.pintar();
    }

    fn rotular_por(&mut self, texto: String, dura: Duration) {
        let now = Instant::now();
        self.rotulo = Some((texto, now + dura));
        self.rotulo_reveal.show(now, true);
        ventana::temporizar(self.hwnd, ventana::T_ROTULO, dura);
    }

    /// Ajusta todo al tamaño actual de la ventana. Con `recargar`, pide la foto a la medida.
    pub fn cambiar_tamano(&mut self, recargar: bool) {
        let nuevo = ventana::tamano(self.hwnd);
        if nuevo.0 == 0 || nuevo.1 == 0 {
            return; // minimizada
        }
        self.avanzar(); // por si una animación quedó en pausa
        if nuevo != self.tamano {
            self.animations.reset();
            self.tamano = nuevo;
            self.vista.cambiar_ventana(nuevo);
            self.por_vaciar = true;
            if self.gpu.as_mut().is_some_and(|g| g.redimensionar(nuevo).is_err()) {
                self.perder_gpu();
            }
            self.update_buttons(Instant::now());
            self.pintar();
        }
        if recargar && self.galeria.is_some() {
            self.pedir();
        }
        self.schedule_texture_preload();
    }

    pub fn vencio(&mut self, temporizador: usize) {
        if temporizador == ventana::T_VUELO {
            self.terminar_vuelo();
            self.tras_presentar();
            return;
        }
        if temporizador == ventana::T_PRELOAD {
            self.preload_texture();
            return;
        }
        match temporizador {
            ventana::T_ESPERA if !self.visible && self.esperando.is_some() => {
                self.aviso_pendiente = true;
                self.avisar_espera();
            }
            ventana::T_ESPERA if self.visible => self.preparar_lo_demas(),
            ventana::T_GPU if !self.visible => {
                self.sin_esperar = true;
                self.avisar_espera();
                self.presentar();
            }
            ventana::T_ROTULO => {
                self.rotulo_reveal.hide(Instant::now(), true);
            }
            ventana::T_TOAST => {
                self.overlay.hide_toast(Instant::now());
            }
            _ => {}
        }
        self.pintar();
    }

    /// Muestra la ventana sin la foto, porque está tardando.
    fn avisar_espera(&mut self) {
        if self.visible || !self.aviso_pendiente || self.esperando.is_none() {
            return;
        }
        if self.esperar_gpu_traslucida() {
            return;
        }
        self.mostrar_ventana();
        // Con esto ya se puede pasar a otra, si esta tarda demasiado.
        self.leer_carpeta();
        ventana::temporizar(self.hwnd, ventana::T_ESPERA, EXCLUSIVA - PACIENCIA);
    }

    /// `true` si la ventana todavía no se puede mostrar traslúcida, pero falta poco para eso.
    fn esperar_gpu_traslucida(&self) -> bool {
        let esperar = self.opciones.aspecto.transparencia > 0
            && self.gpu.is_none()
            && self.gpu_pedida
            && !self.sin_esperar;
        if esperar {
            ventana::temporizar(self.hwnd, ventana::T_GPU, ESPERA_GPU_TRASLUCIDA);
        }
        esperar
    }

    // --- Pintura -------------------------------------------------------------------------------

    fn presentar(&mut self) {
        if self.visible {
            self.pintar();
            if self.mostrada.is_some() || self.error.is_some() {
                self.tras_presentar();
            }
            return;
        }
        if self.mostrada.is_none() && self.error.is_none() {
            return;
        }
        if self.esperar_gpu_traslucida() {
            return;
        }
        if self.necesita_compositor() && self.gpu.is_none() && self.gpu_pedida && !self.sin_esperar
        {
            return ventana::temporizar(self.hwnd, ventana::T_GPU, ESPERA_GPU);
        }
        marcar("foto");
        if let Some(dura) = self.despegar() {
            // El compositor ya tiene su propia foto. Mientras la anima hay tiempo
            // para preparar el cuadro definitivo, que queda oculto hasta el relevo.
            self.visible = true;
            self.transparente = true;
            ventana::transparentar(self.hwnd, true);
            gdi::vaciar(self.hwnd, self.tamano);
            // Si el vuelo empieza con la ventana oculta se puede perder la miniatura.
            // Activarla después de Commit permite solapar el foco con la composición.
            ventana::mostrar_para_efecto(self.hwnd);
            marcar("inicio_efecto");
            let fondo = self.fondo();
            let comienzo = Instant::now();
            let fallo = self.gpu.as_ref().is_some_and(|g| g.iniciar_vuelo().is_err());
            ventana::activar(self.hwnd);
            if fallo {
                self.perder_gpu();
            }
            self.pintar();
            if self.gpu.is_none() {
                // Se perdió durante el dibujo. Cubrir la espera con GDI.
                self.pintar();
            } else if !fallo {
                let falta = dura.saturating_sub(comienzo.elapsed()).max(Duration::from_millis(1));
                self.vuelo_fondo = Some(fondo);
                ventana::temporizar(self.hwnd, ventana::T_VUELO, falta);
                marcar("pintado");
                return;
            }
            // 开屏动画未能启动或 GPU 中途丢失：窗口已显示，直接恢复过渡。
            ventana::permitir_transiciones(self.hwnd);
            marcar("vuelo_compositor");
        } else {
            // Se suelta al final, cuando la ventana ya está pintada debajo.
            let _apertura = self.volar_sin_gpu();
            self.mostrar_ventana();
        }
        marcar("pintado");
        self.tras_presentar();
    }

    /// Efecto de apertura terminado: entrega el cuadro definitivo sin bloquear el bucle de mensajes.
    fn terminar_vuelo(&mut self) {
        let Some(fondo) = self.vuelo_fondo.take() else { return };
        let fallo =
            self.gpu.as_mut().is_some_and(|g| g.terminar_vuelo(Duration::ZERO, fondo).is_err());
        if fallo {
            self.perder_gpu();
        }
        if self.gpu.is_none() {
            self.pintar();
        }
        ventana::permitir_transiciones(self.hwnd);
        marcar("vuelo_compositor");
    }

    fn tras_presentar(&mut self) {
        if self.terminar_medicion() {
            return;
        }
        self.preparar_lo_demas();
        // El temporizador puede preparar las vecinas antes de que termine una foto lenta.
        // Esperar al dibujo de la foto, incluso si la ventana ya estaba visible.
        if let Some(ruta) = self.opciones.foto.take()
            && let Some(m) = &self.mostrada
            && m.ruta == ruta
            && let Some(inicio) = crate::tiempos::inicio()
        {
            self.cargador.registrar_adelanto(&ruta, &m.foto, inicio);
        }
    }

    /// Con `--tiempos`, anota y cierra apenas se ve la foto. También si tardó tanto que la ventana
    /// se mostró antes que ella.
    fn terminar_medicion(&mut self) -> bool {
        if self.mostrada.is_none() && self.error.is_none() {
            return false;
        }
        // Una sola vez: hasta que se cierre pueden llegar más avisos.
        let Some(archivo) = self.opciones.tiempos.take() else { return false };
        ventana::esperar_composicion();
        marcar("compuesto");
        let pintor = if self.gpu.is_some() { "compositor" } else { "gdi" };
        _ = anotar(&archivo, pintor, self.mostrada.as_ref().map(|m| m.foto.etapas));
        ventana::terminar();
        true
    }

    fn vuelo(&self, dura: Duration, desde: POINT) -> apertura::Vuelo {
        apertura::Vuelo {
            area: ventana::interior(self.hwnd),
            desde,
            densidad: ventana::densidad(self.hwnd),
            dura,
        }
    }

    /// 为开屏动画准备不透明临时图，使棋盘格与最终静止画面按窗口坐标对齐。
    fn mapa_para_vuelo(&self, mapa: &Mapa, client_size: (usize, usize)) -> Option<Mapa> {
        if self.alpha_mode != AlphaMode::Checkerboard {
            return None;
        }
        if mapa.bgrx.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
            return None;
        }
        let offset_x = (client_size.0 as i64 - mapa.ancho as i64) / 2;
        let offset_y = (client_size.1 as i64 - mapa.alto as i64) / 2;
        Some(compose_checkerboard(mapa, offset_x, offset_y))
    }

    /// 按当前视图的目标显示尺寸准备开屏动画图，保持小图自动缩放的像素效果。
    fn mapa_para_escala(&self, mapa: &Mapa) -> Option<Mapa> {
        if self.vista.escala() <= 1.0 {
            return None;
        }
        let (_, _, width, height) = self.vista.rectangulo();
        let target_w = width.round().max(1.0) as usize;
        let target_h = height.round().max(1.0) as usize;
        if (target_w, target_h) == (mapa.ancho, mapa.alto) {
            return None;
        }
        Some(gdi::scale_nearest(mapa, target_w, target_h))
    }

    /// Deja listo el efecto para que lo haga el compositor, si puede.
    fn despegar(&mut self) -> Option<Duration> {
        let (dura, desde) = self.opciones.efecto?;
        let vuelo = self.vuelo(dura, desde).en_ventana();
        let fondo = self.fondo();
        let base = &self.mostrada.as_ref()?.foto.mapa;
        let escalado = self.mapa_para_escala(base);
        let mapa = escalado.as_ref().unwrap_or(base);
        let ancho = (vuelo.area.right - vuelo.area.left) as usize;
        let alto = (vuelo.area.bottom - vuelo.area.top) as usize;
        let compuesto = self.mapa_para_vuelo(mapa, (ancho, alto));
        let mapa = compuesto.as_ref().unwrap_or(mapa);
        self.gpu.as_mut()?.despegar(&vuelo, mapa, fondo).then_some(dura)
    }

    /// El mismo efecto, cuadro por cuadro con el procesador.
    fn volar_sin_gpu(&self) -> Option<apertura::Apertura> {
        let (dura, desde) = self.opciones.efecto?;
        let vuelo = self.vuelo(dura, desde);
        let base = &self.mostrada.as_ref()?.foto.mapa;
        let escalado = self.mapa_para_escala(base);
        let mapa = escalado.as_ref().unwrap_or(base);
        let ancho = (vuelo.area.right - vuelo.area.left) as usize;
        let alto = (vuelo.area.bottom - vuelo.area.top) as usize;
        let compuesto = self.mapa_para_vuelo(mapa, (ancho, alto));
        let mapa = compuesto.as_ref().unwrap_or(mapa);
        let a = apertura::volar(&vuelo, mapa, self.fondo().0)
            .inspect_err(|e| ventana::registrar(&format!("sin efecto de apertura: {e}")))
            .ok()?;
        marcar("vuelo_procesador");
        Some(a)
    }

    /// Rehace lo que está escrito en pantalla.
    pub fn cambiar_idioma(&mut self) {
        if let (Some((_, e)), Some(g)) = (&self.error, &self.galeria) {
            self.error = Some((no_se_pudo_abrir(g.actual(), e), e.clone()));
        }
        self.rotulo = None;
        self.rotulo_reveal.hide(Instant::now(), false);
        self.refresh_info_panel();
        self.pintar();
    }

    fn mostrar_ventana(&mut self) {
        self.visible = true;
        if std::mem::take(&mut self.tapada) {
            let mapa = self.mostrada.as_ref().map(|m| &m.foto.mapa);
            if self.vista.escala() <= 1.0
                && adelanto::terminar(mapa, self.tamano)
                && let Some(m) = mapa
            {
                gdi::pintar_barras(self.hwnd, self.tamano, (m.ancho, m.alto), self.fondo().0);
                marcar("barras");
            } else {
                self.pintar();
            }
            ventana::destapar(self.hwnd);
            ventana::permitir_transiciones(self.hwnd);
            return;
        }
        // Aparece ya dibujada y transparente: al revés se vería un instante en negro.
        let presentada = self.gpu.as_ref().is_some_and(Gpu::es_compuesta) && self.pintar_cuadro();
        ventana::mostrar(self.hwnd);
        if presentada && ventana::tamano(self.hwnd) == self.tamano {
            // Mostrar puede ensuciar el fondo de GDI, pero el compositor conserva el cuadro.
            // Otro Present del mismo dibujo puede esperar un refresco entero.
            gdi::vaciar(self.hwnd, self.tamano);
        } else {
            self.por_vaciar = true;
            self.pintar();
        }
        ventana::permitir_transiciones(self.hwnd);
    }

    /// Todo lo que puede esperar a que la primera foto esté en pantalla.
    fn preparar_lo_demas(&mut self) {
        if std::mem::replace(&mut self.preparado, true) {
            return;
        }
        self.pedir_gpu();
        if !self.carpeta_leida {
            self.leer_carpeta();
        }
        self.cargador.adelantar_vecinas();
        self.schedule_texture_preload();
        dinamico::aceptar_arrastre(self.hwnd);
        let config_error = !preferencias::errores_config().is_empty();
        let keymap_error = !keymap::errors().is_empty();
        if config_error || keymap_error {
            self.config_errors_panel.show(Instant::now());
            let mensaje = match (config_error, keymap_error, preferencias::fallback_config()) {
                (true, true, _) => textos().config_errores_ambos,
                (true, false, true) => textos().config_invalida,
                (true, false, false) => textos().config_campos_invalidos,
                (false, true, _) => textos().keymap_invalida,
                (false, false, _) => unreachable!(),
            };
            self.rotular_por(mensaje.into(), DURACION_AVISO);
            self.pintar();
        } else if self.galeria.is_some() && preferencias::estrenar() {
            self.rotular_por(textos().aviso_menu.into(), DURACION_AVISO);
        }
    }

    /// Windows pide repintar. `borrada`: se perdió algo de lo que había.
    pub fn repintar(&mut self, borrada: bool) {
        self.por_vaciar |= borrada;
        self.pintar();
    }

    pub fn pintar(&mut self) {
        self.pintar_cuadro();
    }

    /// Devuelve true si la GPU aceptó el cuadro con la foto y no estaba tapada.
    fn pintar_cuadro(&mut self) -> bool {
        if !self.visible {
            return false;
        }
        let now = Instant::now();
        let fade_duration = image_transition::duration();
        let previous_opacity = self.animations.previous_opacity(now, fade_duration);
        let fade_running = previous_opacity.is_some();
        let previous_opacity = previous_opacity.unwrap_or(0.0);
        if !fade_running && self.animations.finish_transition(self.gpu.as_mut()) {
            self.schedule_texture_preload();
        }
        let compuesta = self.gpu.as_ref().is_some_and(Gpu::es_compuesta);
        if self.transparente != compuesta {
            self.transparente = compuesta;
            self.por_vaciar = true;
            ventana::transparentar(self.hwnd, compuesta);
        }
        if self.gpu.is_some() {
            self.animar();
        }
        let zoom_running = if self.gpu.is_some() {
            self.advance_zoom_animation();
            self.animations.is_zoom_running()
        } else {
            false
        };
        let fondo = self.fondo();
        let alpha_background = self.alpha_background();
        let density = ventana::densidad(self.hwnd);
        let info_snapshot = if self.gpu.is_some() && !self.en_bienvenida() {
            self.info_panel.snapshot(now, self.tamano, density, textos().info_title)
        } else {
            None
        };
        let config_errors_snapshot = if self.gpu.is_some() {
            self.config_errors_panel.snapshot(
                now,
                self.tamano,
                density,
                textos().config_errors_title,
                textos().config_errors_more,
            )
        } else {
            None
        };
        let toast_snapshot = self.overlay.toast_snapshot(now);
        let mut ui_commands = Vec::new();
        if self.gpu.is_some() {
            if let Some(snapshot) = info_snapshot.as_ref() {
                snapshot.commands(&mut ui_commands);
            }
            if let Some(snapshot) = config_errors_snapshot.as_ref() {
                snapshot.commands(&mut ui_commands);
            }
            if !self.en_bienvenida() {
                self.overlay.draw_buttons(&mut ui_commands, now, density);
            }
            if let Some(snapshot) = toast_snapshot.as_ref() {
                let style = overlay::toast_style(self.tamano.0, density);
                ui_commands.push(snapshot.command(&style));
            }
        }
        let overlay_running = self.gpu.is_some() && self.overlay.is_animating(now);
        let info_running = self.gpu.is_some() && self.info_panel.is_animating(now);
        let config_errors_running =
            self.gpu.is_some() && self.config_errors_panel.is_animating(now);
        let Some(gpu) = &mut self.gpu else {
            let base = self
                .mostrada
                .as_ref()
                .map(|m| &m.foto.mapa)
                // Tras achicar la ventana, el mapa viejo no entra: espera al nuevo.
                .filter(|m| m.ancho <= self.tamano.0 && m.alto <= self.tamano.1);
            let escalado = base.and_then(|m| {
                let (target_w, target_h) = scaled_target_size(&self.vista)?;
                if (target_w, target_h) == (m.ancho, m.alto)
                    || target_w > self.tamano.0
                    || target_h > self.tamano.1
                {
                    return None;
                }
                Some(gdi::scale_nearest(m, target_w, target_h))
            });
            let mapa = escalado.as_ref().or(base);
            gdi::pintar(self.hwnd, self.tamano, mapa, fondo.0, alpha_background);
            return false;
        };

        // 让矢量动画按当前显示尺寸重绘，而不是固定使用首次加载时的尺寸。
        if let Some((_, a)) = &self.animacion {
            let (_, _, w, h) = self.vista.rectangulo();
            a.mirar(w.max(h).min(gpu.max_lado() as f64));
        }
        let vista = self.vista;
        let window = self.tamano;
        let mut foto = None;
        if let Some(m) = &mut self.mostrada {
            if m.textura.is_none() {
                let clave = m.ruta.cache_key();
                m.textura = gpu
                    .take_cached_texture(&clave, &m.foto)
                    .or_else(|| gpu.subir(&m.foto.mapa).ok());
            }
            foto = displayed_layer(m, &vista, window, gpu);
        }
        let saliente = if fade_running {
            self.animations.previous()
        } else {
            None
        };

        // 加载圆点只提示切图时的首屏等待，缩放触发的原尺寸补载不显示。
        let expecting_loading = self.esperando.is_some_and(|t| t.elapsed() >= PACIENCIA);
        if expecting_loading {
            self.loading_reveal.show(now, true);
        } else {
            self.loading_reveal.hide(now, true);
        }
        let loading_running = self.loading_reveal.is_animating(now);
        let cargando = self.loading_reveal.value(now).map(|(scale, _)| scale);

        let en_bienvenida = self.galeria.is_none();
        if !self.rotulo_reveal.is_visible() && !self.rotulo_reveal.is_animating(now) {
            self.rotulo = None;
        }
        let rotulo = self
            .rotulo
            .as_ref()
            .and_then(|(texto, _)| self.rotulo_reveal.value(now).map(|(a, _)| (texto.as_str(), a)));
        let rotulo_running = self.rotulo_reveal.is_animating(now);
        let (animada, opacidad) = self
            .bienvenida
            .filter(|_| en_bienvenida && ventana::con_animaciones())
            .map_or((None, 1.0), |t| {
                let s = t.elapsed().as_secs_f64();
                (pose(s), opacidad_marca(s) as f32)
            });
        let escena = Escena {
            fondo,
            foto,
            previous_photo_opacity: previous_opacity,
            previous_photo: saliente,
            logo: en_bienvenida.then_some(animada.unwrap_or(Pose::QUIETA)),
            opacidad,
            mensaje: if en_bienvenida {
                Some(textos().invitacion)
            } else {
                self.error.as_ref().map(|e| &*e.0)
            },
            rotulo,
            cargando,
            densidad: ventana::densidad(self.hwnd),
            alpha_background,
            ui: Some(UiFrame::new(&ui_commands)),
        };
        let sigue = fade_running
            || cargando.is_some()
            || loading_running
            || animada.is_some()
            || zoom_running
            || overlay_running
            || info_running
            || config_errors_running
            || rotulo_running;
        let presentada = match gpu.dibujar(&escena) {
            Ok(presentada) => presentada,
            Err(e) => {
                ventana::registrar(&format!("se perdió la GPU: {e}"));
                self.perder_gpu();
                return false;
            }
        };
        if sigue {
            if presentada {
                gpu.repintar();
            } else {
                // Tapada, Present no espera al monitor: sin esta pausa giraría en vacío.
                ventana::temporizar(self.hwnd, ventana::T_CUADRO, Duration::from_millis(100));
            }
        }
        if compuesta && std::mem::take(&mut self.por_vaciar) {
            gdi::vaciar(self.hwnd, self.tamano);
        }
        presentada && foto.is_some()
    }

    /// El controlador se reinició o cambió la tarjeta: se empieza de nuevo.
    fn perder_gpu(&mut self) {
        self.animations.reset();
        self.gpu = None;
        self.fallos_gpu += 1;
        self.soltar_texturas();
        self.pedir_gpu();
    }

    fn soltar_texturas(&mut self) {
        self.animations.cancel_transition();
        if let Some(m) = &mut self.mostrada {
            m.textura = None;
            m.auto_textura = None;
            m.completa = Completa::No;
        }
    }
}

/// 当前图片实际要绘制的纹理与显示矩形；同时处理自动放大缓存和动画完整帧。
fn displayed_layer<'a>(
    m: &'a mut Mostrada,
    vista: &Vista,
    window: (usize, usize),
    gpu: &Gpu,
) -> Option<(&'a Textura, Rectangulo)> {
    let mapa = &m.foto.mapa;
    let (w, h) = (mapa.ancho, mapa.alto);
    if vista.esta_ajustada() && vista.escala() <= 1.0 {
        // 像素对齐，与 GDI 首帧保持相同的位置。即使当前纹理还是旧的窗口尺寸，
        // 也先按目标尺寸居中，避免新纹理到达后位置跳动。
        let (target_w, target_h) =
            encajar(m.foto.original.0, m.foto.original.1, window.0, window.1);
        let x = (window.0 - target_w) / 2;
        let y = (window.1 - target_h) / 2;
        let textura = match &m.completa {
            Completa::Lista(t) if m.foto.animada => Some(t),
            _ => m.textura.as_ref(),
        };
        return textura.map(|t| {
            (t, (x as f64, y as f64, target_w as f64, target_h as f64))
        });
    }
    if vista.esta_ajustada()
        && vista.escala() > 1.0
        && !m.foto.animada
        && let Some((target_w, target_h)) = scaled_target_size(vista)
        && target_w <= window.0
        && target_h <= window.1
    {
        // 与 GDI 首帧保持相同的整数尺寸、位置和最近邻像素效果。
        let key = (target_w, target_h);
        if key == (w, h) {
            let x = (window.0 - w) / 2;
            let y = (window.1 - h) / 2;
            return m.textura.as_ref().map(|t| (t, (x as f64, y as f64, w as f64, h as f64)));
        }
        if m.auto_textura.as_ref().map(|(k, _)| *k) != Some(key) {
            let escalado = gdi::scale_nearest(mapa, target_w, target_h);
            m.auto_textura = gpu.subir(&escalado).ok().map(|t| (key, t));
        }
        let x = (window.0 - target_w) / 2;
        let y = (window.1 - target_h) / 2;
        return m.auto_textura.as_ref().map(|(_, t)| {
            (t, (x as f64, y as f64, target_w as f64, target_h as f64))
        });
    }
    let textura = match &m.completa {
        Completa::Lista(t) => Some(t),
        _ => m.textura.as_ref(),
    };
    let mut r = vista.rectangulo();
    if vista.escala() == 1.0 {
        (r.0, r.1) = (r.0.round(), r.1.round());
    }
    textura.map(|t| (t, r))
}

fn subir_girado(gpu: &Gpu, m: &Mapa, giro: u8) -> Option<Textura> {
    if giro == 0 {
        return gpu.subir(m).ok();
    }
    gpu.subir(&Orientacion::NORMAL.girar(giro).copiar(m, nucleos())).ok()
}

/// 放大显示时的整数目标尺寸；GDI 和 GPU 首帧共用，避免切换时跳动。
fn scaled_target_size(vista: &Vista) -> Option<(usize, usize)> {
    if vista.escala() <= 1.0 {
        return None;
    }
    let (_, _, width, height) = vista.rectangulo();
    Some((width.round().max(1.0) as usize, height.round().max(1.0) as usize))
}



