//! Estado del visor: qué foto se ve, cómo, y qué falta cargar.

use crate::gpu::{Dispositivos, Escena, Gpu, Textura};
use crate::idioma::{no_se_pudo_abrir, porcentaje, textos};
use crate::preferencias::{self, Aspecto};
use crate::tiempos::{anotar, marcar};
use crate::ui::{
    Border as UiBorder, Button as UiButton, ButtonStyle, ButtonTransition, ButtonTransitionScope,
    ButtonVisual, Color as UiColor, Easing, Point as UiPoint, Rect as UiRect, Reveal, Toast as UiToast,
    ToastStyle, ToastTransition, UiCommand, UiFrame,
};
use crate::ventana::{self, Buzon};
use crate::{adelanto, apertura, dinamico, gdi, keymap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT};
use zas_nucleo::marca::{Pose, opacidad as opacidad_marca, pose};
use zas_nucleo::{
    AlphaBackground, AlphaMode, Animacion, Cambio, Cargador, Foto, Galeria, Mapa, Orientacion,
    Rectangulo, Vista, compose_checkerboard, encajar, nucleos,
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
const DURACION_TOAST: Duration = Duration::from_millis(1600);
const DURACION_AVISO: Duration = Duration::from_secs(5);
const PASO_ZOOM: f64 = 1.25;
/// 缩放过渡动画时长。
const ZOOM_DURATION: Duration = Duration::from_millis(150);
/// 相邻图片 GPU 纹理预热的延迟，避开首屏和刚切换时的关键帧。
const TEXTURE_PRELOAD_DELAY: Duration = Duration::from_millis(40);
/// 上一张/下一张按钮的命中区域扩张（逻辑像素）。
const BUTTON_HIT_PADDING: f32 = 8.0;

#[derive(Default)]
pub struct Opciones {
    pub foto: Option<PathBuf>,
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
    Carpeta(Galeria),
    Gpu(windows::core::Result<Dispositivos>),
    /// El número es el del pedido.
    Completa(u64, Result<Foto, zas_nucleo::Error>),
    /// La animación tiene un cuadro para mostrar.
    Cuadro,
}

struct Mostrada {
    ruta: PathBuf,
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
    /// Desde cuándo, y con qué número: la respuesta a un pedido anterior ya no sirve.
    Pedida(Instant, u64),
    Lista(Textura),
    Fallida,
}

/// 缩放过渡动画的起止视图和时间信息。
struct ZoomAnimation {
    from: Vista,
    to: Vista,
    started: Instant,
    duration: Duration,
}

/// 图片切换时的交叉淡化：新图垫在下方，旧图在上方淡出。
struct ImageTransition {
    previous: (Textura, Rectangulo),
    started: Instant,
    /// 淡出结束后可回收到纹理缓存的旧图主纹理。
    recycled: Option<(PathBuf, Arc<Foto>, Textura)>,
}

pub struct App {
    hwnd: HWND,
    buzon: Buzon,
    opciones: Opciones,
    /// 当前会话使用的透明背景模式，不写入配置文件。
    alpha_mode: AlphaMode,
    /// 当前会话是否循环查看图片列表（右键菜单临时开关）。
    loop_gallery: bool,
    /// 上一张/下一张按钮的显隐和交互状态。
    previous_button: UiButton,
    next_button: UiButton,
    /// 最近一次点击按钮的时间，用于吞掉边界处紧接着到来的双击消息。
    last_button_click: Option<Instant>,
    cargador: Cargador,
    galeria: Option<Galeria>,
    /// Movimiento pedido antes de terminar de leer la carpeta.
    movimiento_pendiente: isize,
    carpeta_leida: bool,
    /// Sentido en el que se viene avanzando: 1 o -1.
    hacia: isize,
    mostrada: Option<Mostrada>,
    /// La que se está reproduciendo, y de qué archivo es.
    animacion: Option<(PathBuf, Animacion)>,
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
    /// 当前缩放过渡动画；结束后保留最终视图。
    zoom_animation: Option<ZoomAnimation>,
    /// 当前切换图片的交叉淡化状态；结束后释放旧图纹理。
    image_transition: Option<ImageTransition>,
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
    /// 顶部居中 Toast 组件。
    toast: UiToast,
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
        Self {
            hwnd,
            buzon,
            opciones,
            alpha_mode: AlphaMode::Checkerboard,
            loop_gallery: preferencias::loop_gallery(),
            previous_button: UiButton::new(UiPoint::new(-12.0, 0.0)),
            next_button: UiButton::new(UiPoint::new(12.0, 0.0)),
            last_button_click: None,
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
            zoom_animation: None,
            image_transition: None,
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
            toast: UiToast::new(ToastTransition {
                show_duration: Duration::from_millis(180),
                hide_duration: Duration::from_millis(140),
                easing: Easing::EaseOutCubic,
            }),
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
            self.abrir_ruta(foto);
            adelanto::estrenar();
        } else {
            adelanto::empezar(None);
            self.mostrar_ventana();
            self.preparar_lo_demas();
        }
    }

    /// Pedido explícito desde el diálogo o al soltar un archivo, nunca en el arranque.
    pub fn abrir(&mut self, ruta: PathBuf) {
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
        self.abrir_ruta(ruta);
    }

    fn abrir_ruta(&mut self, ruta: PathBuf) {
        self.zoom_animation = None;
        self.image_transition = None;
        self.bienvenida = None;
        self.movimiento_pendiente = 0;
        self.carpeta_leida = false;
        self.hacia = 1;
        self.giro = 0;
        self.galeria = Some(Galeria::de_una(ruta));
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

    /// 当前图片的路径；欢迎页还没有图片时返回 `None`。
    pub fn current_path(&self) -> Option<&Path> {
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
        self.image_transition = None;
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
        if self.gpu.as_ref().is_some_and(|g| !g.es_compuesta()) && self.necesita_compositor() {
            // La actual sigue pintando hasta que llegue la que sale por el compositor.
            self.pedir_otra_gpu();
        }
        if antes.color != nuevo.color
            && self.alpha_mode == AlphaMode::BackgroundColor
            && self.galeria.is_some()
        {
            // 使用背景颜色模式时，图片中的透明部分需要按新颜色重新合成。
            self.image_transition = None;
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
        ventana::titular(self.hwnd, g.actual());
        self.encargar();
        self.esperando = Some(Instant::now());
        self.error = None;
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
                    m.ruta == ruta && m.giro == self.giro && m.foto.original == foto.original
                });
                if misma && self.mostrada.as_ref().is_some_and(|m| Arc::ptr_eq(&m.foto, &foto)) {
                    self.esperando = None;
                    // Pudo cancelarse mientras se miraba otra.
                    self.completar();
                    return;
                }
                let ruta = ruta.to_path_buf();
                // 新图真正到来时，先记录当前旧图实际显示的纹理与位置，作为淡入底层。
                let (previous, recycled) = if !misma && self.visible {
                    let vista = self.vista;
                    let window = self.tamano;
                    let mut recycled = None;
                    let previous =
                        if let (Some(old), Some(gpu)) = (&mut self.mostrada, &mut self.gpu) {
                            if old.textura.is_none() {
                                old.textura = gpu
                                    .take_cached_texture(&old.ruta, &old.foto)
                                    .or_else(|| gpu.subir(&old.foto.mapa).ok());
                            }
                            // 主纹理未旋转且不是动图时，淡出后可直接放回缓存复用。
                            if old.giro == 0 && !old.foto.animada {
                                if let Some(textura) = old.textura.as_ref() {
                                    recycled =
                                        Some((old.ruta.clone(), old.foto.clone(), textura.clone()));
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
                    self.zoom_animation = None;
                    self.vista = Vista::nueva_con_auto(
                        self.tamano,
                        foto.original,
                        preferencias::auto_zoom_threshold() as f64,
                    );
                    ventana::titular(self.hwnd, &ruta);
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
                self.image_transition = if misma || preferencias::image_transition_duration() == 0 {
                    None
                } else {
                    previous.map(|previous| ImageTransition {
                        previous,
                        started: Instant::now(),
                        recycled,
                    })
                };
                self.error = None;
                if misma {
                    // Si se reabrió ampliada, conservar el encuadre y renovar la escala real.
                    self.completar();
                }
            }
            Err(e) => {
                self.error = Some((no_se_pudo_abrir(ruta, &e), e));
                self.mostrada = None;
                self.zoom_animation = None;
                self.image_transition = None;
                ventana::titular(self.hwnd, ruta);
            }
        }
        self.esperando = None;
        self.presentar();
        if self.image_transition.is_none() {
            self.schedule_texture_preload();
        }
    }

    pub fn recibir(&mut self, m: Mensaje) {
        match m {
            Mensaje::FotoLista => self.revisar(),
            Mensaje::Carpeta(g) => {
                // Pudo abrirse otra foto mientras se leía la carpeta.
                if self.galeria.as_ref().is_some_and(|a| a.actual() == g.actual()) {
                    self.galeria = Some(g);
                    self.carpeta_leida = true;
                    let pasos = std::mem::take(&mut self.movimiento_pendiente);
                    if pasos != 0 {
                        self.mover(pasos, false);
                    } else {
                        self.encargar();
                    }
                    self.update_buttons(Instant::now());
                    self.schedule_texture_preload();
                    self.pintar();
                }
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
                if self.image_transition.is_none() {
                    self.schedule_texture_preload();
                }
            }
            Mensaje::Completa(pedido, r) => {
                let (Some(m), Some(gpu)) = (&mut self.mostrada, &self.gpu) else { return };
                if !matches!(m.completa, Completa::Pedida(_, p) if p == pedido) {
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
        if self.image_transition.is_some() {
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
                Animacion::nueva_con_fondo(ruta, self.alpha_background(), repetir, avisar),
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
        let (ruta, buzon) = (g.actual().to_path_buf(), self.buzon.clone());
        std::thread::spawn(move || buzon.enviar(Mensaje::Carpeta(Galeria::de_carpeta(&ruta))));
    }

    /// Pide la versión a escala real, si se está mirando ampliada y todavía falta.
    fn completar(&mut self) {
        if self.vista.esta_ajustada() {
            return;
        }
        let (Some(m), Some(gpu)) = (&mut self.mostrada, &self.gpu) else { return };
        // Puede seguir a la vista la anterior, mientras carga otra.
        if self.galeria.as_ref().is_none_or(|g| g.actual() != m.ruta) || m.giro != self.giro {
            return;
        }
        let entera = (m.foto.mapa.ancho, m.foto.mapa.alto) == m.foto.original;
        // Los cuadros de una animación ya vienen a escala real.
        if entera || m.foto.animada || !matches!(m.completa, Completa::No) {
            return;
        }
        self.pedidos += 1;
        let (pedido, buzon) = (self.pedidos, self.buzon.clone());
        m.completa = Completa::Pedida(Instant::now(), pedido);
        self.cargador.completa(m.ruta.clone(), gpu.max_lado(), move |r| {
            buzon.enviar(Mensaje::Completa(pedido, r))
        });
        ventana::temporizar(self.hwnd, ventana::T_ESPERA, PACIENCIA);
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

    pub fn toggle_gallery_loop(&mut self) {
        self.loop_gallery = !self.loop_gallery;
        let now = Instant::now();
        self.update_buttons(now);
        self.schedule_texture_preload();
        self.pintar();
    }

    /// 更新鼠标在客户区的位置，并驱动按钮显隐动画。
    pub fn set_pointer(&mut self, position: Option<(f32, f32)>) {
        let point = position.map(|(x, y)| UiPoint::new(x, y));
        let now = Instant::now();
        let changed = self.previous_button.pointer_move(point, now)
            | self.next_button.pointer_move(point, now);
        if changed {
            self.pintar();
        }
    }

    /// 点击落在可用按钮命中区域时切换图片，返回是否消费了这次点击。
    pub fn click_button(&mut self, point: (f64, f64)) -> bool {
        if self.en_bienvenida() || self.gpu.is_none() {
            return false;
        }
        let point = UiPoint::new(point.0 as f32, point.1 as f32);
        let now = Instant::now();
        let steps = if self.previous_button.pointer_down(point, now) {
            -1
        } else if self.next_button.pointer_down(point, now) {
            1
        } else {
            return false;
        };
        self.last_button_click = Some(now);
        if self.can_move(steps) {
            self.mover(steps, false);
        } else {
            let t = textos();
            let message = if steps < 0 { t.at_first_image } else { t.at_last_image };
            self.show_toast(message);
        }
        true
    }

    /// 在视口中央上方显示一条 Toast 提示。
    fn show_toast(&mut self, message: &str) {
        let now = Instant::now();
        self.toast.show(message, now);
        ventana::temporizar(self.hwnd, ventana::T_TOAST, DURACION_TOAST);
        self.pintar();
    }

    /// 松开左键或鼠标离开时清除按钮按下状态。
    pub fn release_button_press(&mut self) {
        let changed = self.previous_button.pointer_up() | self.next_button.pointer_up();
        if changed {
            self.pintar();
        }
    }

    /// 双击落在按钮上时按一次点击处理；若第一次点击后按钮已隐藏，也吞掉这次双击，避免误触双击快捷键。
    pub fn double_click_button(&mut self, point: (f64, f64)) -> bool {
        if self.click_button(point) {
            return true;
        }
        let recent = self
            .last_button_click
            .is_some_and(|t| t.elapsed() <= Duration::from_millis(600));
        if recent {
            self.last_button_click = Some(Instant::now());
        }
        recent
    }

    fn can_move(&self, steps: isize) -> bool {
        self.galeria.as_ref().is_some_and(|g| g.can_move(steps, self.loop_gallery))
    }

    fn button_geometry(&self) -> Option<(UiRect, UiRect)> {
        let density = ventana::densidad(self.hwnd);
        let diameter = 44.0 * density;
        let margin = 18.0 * density;
        let padding = BUTTON_HIT_PADDING * density;
        let (width, height) = (self.tamano.0 as f32, self.tamano.1 as f32);
        if width < diameter * 2.0 + margin * 2.0 + padding * 2.0
            || height < diameter + margin * 2.0
        {
            return None;
        }
        let y = (height - diameter) * 0.5;
        Some((
            UiRect::new(margin, y, diameter, diameter),
            UiRect::new(width - margin - diameter, y, diameter, diameter),
        ))
    }

    /// 把按钮几何和可用状态作为抽象数据交给 UI 组件，返回是否需要重绘。
    fn update_buttons(&mut self, now: Instant) -> bool {
        let density = ventana::densidad(self.hwnd);
        let padding = BUTTON_HIT_PADDING * density;
        let (left, right, enabled) = match self.button_geometry() {
            Some((left, right)) => {
                let enabled = self.galeria.as_ref().is_some_and(|g| g.posicion().1 > 1);
                (left, right, enabled)
            }
            None => (UiRect::default(), UiRect::default(), false),
        };
        let left_changed = self.previous_button.update_layout(left, padding, enabled, now);
        let right_changed = self.next_button.update_layout(right, padding, enabled, now);
        left_changed || right_changed
    }

    fn buttons_animating(&self, now: Instant) -> bool {
        self.previous_button.is_animating(now) || self.next_button.is_animating(now)
    }

    fn button_commands<'a>(&mut self, commands: &mut Vec<UiCommand<'a>>, now: Instant) {
        if self.en_bienvenida() {
            return;
        }
        let style = button_style(ventana::densidad(self.hwnd));
        self.previous_button.draw(commands, now, "‹", &style);
        self.next_button.draw(commands, now, "›", &style);
    }

    pub fn ir_al_extremo(&mut self, final_: bool) {
        self.hacia = if final_ { -1 } else { 1 };
        let movio = self.galeria.as_mut().is_some_and(|g| g.ir_al_extremo(final_));
        self.tras_mover(movio);
    }

    /// 安排一次低优先级纹理预热；当前正处于切换淡化或窗口未显示时跳过。
    fn schedule_texture_preload(&self) {
        if self.visible && self.gpu.is_some() && self.galeria.is_some() {
            ventana::temporizar(self.hwnd, ventana::T_PRELOAD, TEXTURE_PRELOAD_DELAY);
        }
    }

    /// 每次只预上传一张相邻静态图片；按浏览方向最多保留三张纹理。
    fn preload_texture(&mut self) {
        if !self.visible || self.esperando.is_some() || self.image_transition.is_some() {
            return;
        }
        let Some(gallery) = &self.galeria else { return };
        let paths = gallery.preload_order(self.hacia, self.loop_gallery);
        let mut retry = false;
        let mut uploaded = false;
        for path in paths {
            let Some(result) = self.cargador.obtener(&path) else {
                retry = true;
                continue;
            };
            let Ok(foto) = result else { continue };
            if foto.animada {
                continue;
            }
            let Some(gpu) = self.gpu.as_mut() else { return };
            if gpu.has_cached_texture(&path, &foto) {
                continue;
            }
            if let Ok(textura) = gpu.subir(&foto.mapa) {
                gpu.store_cached_texture(path, foto, textura);
                uploaded = true;
                break;
            }
        }
        if retry || uploaded {
            self.schedule_texture_preload();
        }
    }

    /// 切换图片后更新信息条、结束旧的交叉淡化并请求新图。
    fn tras_mover(&mut self, movio: bool) {
        let Some(g) = &self.galeria else { return };
        let (n, total) = g.posicion();
        self.rotular(format!("{}  ·  {n} / {total}", nombre(g.actual())));
        if movio {
            self.zoom_animation = None;
            // 连续切换时直接结束上一轮淡化，以当前目标图片作为下一次淡入的起点。
            self.image_transition = None;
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
        self.image_transition = None;
        if let Some(m) = self.mostrada.as_mut().filter(|m| m.ruta == g.actual()) {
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
            self.zoom_animation = None;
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
        let base = self.zoom_animation.as_ref().map_or(self.vista, |a| a.to);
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
        self.image_transition = None;
        if !preferencias::zoom_animation()
            || !self.visible
            || self.gpu.is_none()
            || ventana::tamano(self.hwnd).0 == 0
        {
            self.zoom_animation = None;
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
            self.zoom_animation = None;
            self.vista = target;
            self.rotular(porcentaje(self.vista.escala()));
            self.pintar();
            return;
        }
        self.zoom_animation = Some(ZoomAnimation {
            from: self.vista,
            to: target,
            started: Instant::now(),
            duration: ZOOM_DURATION,
        });
        self.rotular(porcentaje(target.escala()));
        self.pintar();
    }

    /// 按当前时间推进缩放过渡动画，并在动画结束后停在目标视图。
    fn advance_zoom_animation(&mut self) {
        let Some(animation) = self.zoom_animation.take() else { return };
        let elapsed = animation.started.elapsed();
        if elapsed >= animation.duration {
            self.vista = animation.to;
        } else {
            let t = elapsed.as_secs_f64() / animation.duration.as_secs_f64();
            let eased = 1.0 - (1.0 - t).powi(3);
            self.vista = animation.from.interpolate(&animation.to, eased);
            self.zoom_animation = Some(animation);
        }
        self.completar();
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
        self.zoom_animation = None;
        self.image_transition = None;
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
            self.zoom_animation = None;
            self.image_transition = None;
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
                self.toast.hide(Instant::now());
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
            return ventana::destapar(self.hwnd);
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
        if preferencias::error_config().is_some() || keymap::error().is_some() {
            self.rotular_por(textos().config_invalida.into(), DURACION_AVISO);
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
        let mut previous_opacity = 0.0;
        let fade_duration = image_fade_duration();
        let fade_running = match &self.image_transition {
            Some(transition) => {
                let elapsed = now.saturating_duration_since(transition.started);
                if elapsed >= fade_duration {
                    false
                } else {
                    let t = elapsed.as_secs_f32() / fade_duration.as_secs_f32();
                    // 新图保持不透明垫在下方，旧图线性淡出，视觉上等同于新旧图同时淡入淡出。
                    let progress = t.clamp(0.0, 1.0);
                    previous_opacity = 1.0 - progress;
                    true
                }
            }
            None => false,
        };
        if !fade_running {
            if let Some(transition) = self.image_transition.take() {
                if let (Some((path, foto, textura)), Some(gpu)) =
                    (transition.recycled, self.gpu.as_mut())
                {
                    gpu.store_cached_texture(path, foto, textura);
                }
                self.schedule_texture_preload();
            }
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
            self.zoom_animation.is_some()
        } else {
            false
        };
        let fondo = self.fondo();
        let alpha_background = self.alpha_background();
        let toast_snapshot = self.toast.snapshot(now);
        let mut ui_commands = Vec::new();
        if self.gpu.is_some() {
            self.button_commands(&mut ui_commands, now);
            if let Some(snapshot) = toast_snapshot.as_ref() {
                let style = toast_style(self.tamano.0, ventana::densidad(self.hwnd));
                ui_commands.push(snapshot.command(&style));
            }
        }
        let buttons_running = self.gpu.is_some() && self.buttons_animating(now);
        let toast_running = self.gpu.is_some() && self.toast.is_animating(now);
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
        let completa = match &self.mostrada {
            Some(Mostrada { completa: Completa::Pedida(desde, _), .. }) => Some(*desde),
            _ => None,
        };
        let vista = self.vista;
        let window = self.tamano;
        let mut foto = None;
        if let Some(m) = &mut self.mostrada {
            if m.textura.is_none() {
                m.textura = gpu
                    .take_cached_texture(&m.ruta, &m.foto)
                    .or_else(|| gpu.subir(&m.foto.mapa).ok());
            }
            foto = displayed_layer(m, &vista, window, gpu);
        }
        let saliente = if fade_running {
            self.image_transition
                .as_ref()
                .map(|transition| (&transition.previous.0, transition.previous.1))
        } else {
            None
        };

        let expecting_loading = self
            .esperando
            .or(completa)
            .is_some_and(|t| t.elapsed() >= PACIENCIA);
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
            || buttons_running
            || toast_running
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
        self.zoom_animation = None;
        self.image_transition = None;
        self.gpu = None;
        self.fallos_gpu += 1;
        self.soltar_texturas();
        self.pedir_gpu();
    }

    fn soltar_texturas(&mut self) {
        self.image_transition = None;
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
    let a_medida = (w, h) == encajar(m.foto.original.0, m.foto.original.1, window.0, window.1);
    let aligned = vista.esta_ajustada() && a_medida && vista.escala() <= 1.0;
    if aligned {
        // 像素对齐，与 GDI 首帧保持相同的位置。
        let x = (window.0 - w) / 2;
        let y = (window.1 - h) / 2;
        let textura = match &m.completa {
            Completa::Lista(t) if m.foto.animada => Some(t),
            _ => m.textura.as_ref(),
        };
        return textura.map(|t| (t, (x as f64, y as f64, w as f64, h as f64)));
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

/// 从配置读取图片切换过渡时长；设为 0 时不创建过渡。
fn image_fade_duration() -> Duration {
    Duration::from_millis(preferencias::image_transition_duration() as u64)
}

fn subir_girado(gpu: &Gpu, m: &Mapa, giro: u8) -> Option<Textura> {
    if giro == 0 {
        return gpu.subir(m).ok();
    }
    gpu.subir(&Orientacion::NORMAL.girar(giro).copiar(m, nucleos())).ok()
}

fn nombre(ruta: &Path) -> String {
    ruta.file_name().unwrap_or(ruta.as_os_str()).to_string_lossy().into_owned()
}

/// 业务层只向按钮组件提供视觉数据，具体绘制由 UI 组件完成。
fn button_style(density: f32) -> ButtonStyle {
    let visual = |fill: UiColor, border: Option<UiBorder>, text_alpha: f32| ButtonVisual {
        fill: Some(fill),
        border,
        text: UiColor::rgba(255, 255, 255, text_alpha),
    };
    ButtonStyle {
        disabled: visual(UiColor::rgba(22, 24, 30, 0.35), None, 0.45),
        normal: visual(UiColor::rgba(22, 24, 30, 0.55), None, 0.94),
        hovered: visual(UiColor::rgba(22, 24, 30, 0.78), None, 0.94),
        active: visual(UiColor::rgba(10, 12, 16, 0.88), None, 0.94),
        corner_radius: 22.0 * density,
        text_scale: 0.58,
        transition: ButtonTransition {
            duration: Duration::from_millis(120),
            easing: Easing::EaseOutCubic,
            scope: ButtonTransitionScope::ALL,
        },
    }
}

/// 顶部居中 Toast 的视觉数据，位置和大小由视口尺寸与 DPI 决定。
fn toast_style(width: usize, density: f32) -> ToastStyle {
    ToastStyle {
        top_margin: 32.0 * density,
        max_width: (width as f32 - 48.0 * density).max(1.0),
        font_size: 14.0 * density,
        padding_x: 14.0 * density,
        padding_y: 7.0 * density,
        fill: UiColor::rgba(0x16, 0x18, 0x1D, 0.82),
        text: UiColor::rgba(255, 255, 255, 0.95),
    }
}

/// 放大显示时的整数目标尺寸；GDI 和 GPU 首帧共用，避免切换时跳动。
fn scaled_target_size(vista: &Vista) -> Option<(usize, usize)> {
    if vista.escala() <= 1.0 {
        return None;
    }
    let (_, _, width, height) = vista.rectangulo();
    Some((width.round().max(1.0) as usize, height.round().max(1.0) as usize))
}
