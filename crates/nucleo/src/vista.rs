/// Izquierda, arriba, ancho y alto.
pub type Rectangulo = (f64, f64, f64, f64);

/// Qué parte de la foto se ve y a qué tamaño. Las medidas están en píxeles de pantalla.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vista {
    ventana: (f64, f64),
    foto: (f64, f64),
    /// Píxeles de pantalla por píxel de la foto.
    escala: f64,
    /// Dónde cae la esquina superior izquierda de la foto.
    origen: (f64, f64),
    ajustada: bool,
    /// 是否根据图片尺寸自动放大小图。
    auto_zoom: bool,
    /// 自动缩放的长边阈值及目标尺寸。
    auto_zoom_threshold: f64,
}

const ESCALA_MAXIMA: f64 = 32.0;
const DEFAULT_AUTO_ZOOM_THRESHOLD: f64 = 512.0;

impl Vista {
    pub fn nueva(ventana: (usize, usize), foto: (usize, usize)) -> Self {
        Self::nueva_con_auto(ventana, foto, false, DEFAULT_AUTO_ZOOM_THRESHOLD)
    }

    /// 创建设图视图；`auto_zoom` 开启时，长边小于阈值的图片会放大到阈值。
    pub fn nueva_con_auto(
        ventana: (usize, usize),
        foto: (usize, usize),
        auto_zoom: bool,
        auto_zoom_threshold: f64,
    ) -> Self {
        let mut view = Self {
            ventana: (ventana.0.max(1) as f64, ventana.1.max(1) as f64),
            foto: (foto.0.max(1) as f64, foto.1.max(1) as f64),
            escala: 1.0,
            origen: (0.0, 0.0),
            ajustada: true,
            auto_zoom,
            auto_zoom_threshold: auto_zoom_threshold.max(0.0),
        };
        view.ajustar();
        view
    }

    /// 完整显示图片；开启自动缩放时，小图按目标尺寸放大。
    pub fn ajustar(&mut self) {
        self.escala = self.escala_auto();
        self.ajustada = true;
        self.acomodar();
    }

    pub fn esta_ajustada(&self) -> bool {
        self.ajustada
    }

    pub fn escala(&self) -> f64 {
        self.escala
    }

    /// Lugar que ocupa la foto en la ventana; puede sobresalir.
    pub fn rectangulo(&self) -> Rectangulo {
        (self.origen.0, self.origen.1, self.foto.0 * self.escala, self.foto.1 * self.escala)
    }

    pub fn cae_en_la_foto(&self, (x, y): (f64, f64)) -> bool {
        let (izquierda, arriba, ancho, alto) = self.rectangulo();
        (izquierda..izquierda + ancho).contains(&x) && (arriba..arriba + alto).contains(&y)
    }

    /// Cambia la escala dejando quieto el punto de la foto que está bajo el cursor.
    pub fn escalar_en(&mut self, punto: (f64, f64), escala: f64) {
        let minima = self.escala_ajustada();
        let nueva = escala.clamp(minima, ESCALA_MAXIMA.max(minima));
        let razon = nueva / self.escala;
        self.origen.0 = punto.0 - (punto.0 - self.origen.0) * razon;
        self.origen.1 = punto.1 - (punto.1 - self.origen.1) * razon;
        self.escala = nueva;
        let auto = self.escala_auto();
        self.ajustada = (nueva - auto).abs() <= 1e-9 * auto.max(1.0);
        self.acomodar();
    }

    pub fn arrastrar(&mut self, dx: f64, dy: f64) {
        self.origen.0 += dx;
        self.origen.1 += dy;
        self.acomodar();
    }

    /// 按比例和固定缩放中心插值，用于缩放过渡动画。
    pub fn interpolate(&self, target: &Vista, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return *self;
        }
        if t >= 1.0 {
            return *target;
        }
        let scale_ratio = target.escala / self.escala;
        if (scale_ratio - 1.0).abs() < 1e-12 {
            let mut view = *self;
            view.origen.0 = self.origen.0 + (target.origen.0 - self.origen.0) * t;
            view.origen.1 = self.origen.1 + (target.origen.1 - self.origen.1) * t;
            view.ajustada = false;
            view.acomodar();
            return view;
        }
        // 由起止视图反推出缩放中心，使中间帧保持该屏幕点下的图片位置不动。
        let factor = scale_ratio.powf(t);
        let anchor_x = (target.origen.0 - scale_ratio * self.origen.0) / (1.0 - scale_ratio);
        let anchor_y = (target.origen.1 - scale_ratio * self.origen.1) / (1.0 - scale_ratio);
        let scale = self.escala * factor;
        let mut view = Self {
            ventana: self.ventana,
            foto: self.foto,
            escala: scale,
            origen: (
                anchor_x - (anchor_x - self.origen.0) * factor,
                anchor_y - (anchor_y - self.origen.1) * factor,
            ),
            ajustada: false,
            auto_zoom: self.auto_zoom,
            auto_zoom_threshold: self.auto_zoom_threshold,
        };
        view.acomodar();
        view
    }

    pub fn cambiar_ventana(&mut self, ventana: (usize, usize)) {
        let antes = self.ventana;
        self.ventana = (ventana.0.max(1) as f64, ventana.1.max(1) as f64);
        if self.ajustada || self.escala < self.escala_ajustada() {
            self.ajustar();
        } else {
            self.arrastrar((self.ventana.0 - antes.0) / 2.0, (self.ventana.1 - antes.1) / 2.0);
        }
    }

    fn escala_ajustada(&self) -> f64 {
        (self.ventana.0 / self.foto.0).min(self.ventana.1 / self.foto.1).min(1.0)
    }

    /// 自动适应视图的缩放比例；普通大图仍按完整适应窗口处理。
    fn escala_auto(&self) -> f64 {
        let minima = self.escala_ajustada();
        if !self.auto_zoom {
            return minima;
        }
        // 长边达到阈值时跳过自动缩放，保持正常的窗口适应显示。
        let long_side = self.foto.0.max(self.foto.1);
        if long_side >= self.auto_zoom_threshold {
            return minima;
        }
        let target = self.auto_zoom_threshold / long_side;
        let window_fit = (self.ventana.0 / self.foto.0).min(self.ventana.1 / self.foto.1);
        target.min(ESCALA_MAXIMA).min(window_fit).max(minima)
    }

    /// Centra lo que sobra de ventana y no deja que la foto se despegue de los bordes.
    fn acomodar(&mut self) {
        let eje = |origen: f64, foto: f64, ventana: f64| {
            if foto <= ventana {
                ((ventana - foto) / 2.0).floor()
            } else {
                origen.clamp(ventana - foto, 0.0)
            }
        };
        self.origen = (
            eje(self.origen.0, self.foto.0 * self.escala, self.ventana.0),
            eje(self.origen.1, self.foto.1 * self.escala, self.ventana.1),
        );
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cerca(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn empieza_completa_y_centrada() {
        let v = Vista::nueva((1920, 1080), (6000, 4000));
        assert_eq!(v.rectangulo(), (150.0, 0.0, 1620.0, 1080.0));
        let chica = Vista::nueva((1920, 1080), (100, 100));
        assert_eq!(chica.rectangulo(), (910.0, 490.0, 100.0, 100.0));
    }

    #[test]
    fn el_punto_bajo_el_cursor_no_se_mueve() {
        let mut v = Vista::nueva((1920, 1080), (6000, 4000));
        v.escalar_en((960.0, 540.0), 1.0);
        let punto = (700.0, 300.0);
        let en_foto = |v: &Vista| {
            let r = v.rectangulo();
            ((punto.0 - r.0) / v.escala(), (punto.1 - r.1) / v.escala())
        };
        let antes = en_foto(&v);
        v.escalar_en(punto, 2.5);
        let despues = en_foto(&v);
        assert!(cerca(antes.0, despues.0) && cerca(antes.1, despues.1));
        assert!(!v.esta_ajustada());
    }

    #[test]
    fn respeta_los_limites() {
        let mut v = Vista::nueva((1000, 1000), (4000, 2000));
        v.escalar_en((0.0, 0.0), 0.0001);
        assert!(v.esta_ajustada());
        v.escalar_en((500.0, 500.0), 1.0);
        v.arrastrar(1e9, -1e9);
        assert_eq!(v.rectangulo(), (0.0, -1000.0, 4000.0, 2000.0));
        v.escalar_en((0.0, 0.0), 1e9);
        assert_eq!(v.escala(), ESCALA_MAXIMA);
        v.cambiar_ventana((0, 0));
        assert!(v.escala().is_finite());
    }

    #[test]
    fn interpolate_keeps_zoom_anchor() {
        let start = Vista::nueva((1920, 1080), (6000, 4000));
        let anchor = (700.0, 300.0);
        let mut target = start;
        target.escalar_en(anchor, 0.8);
        let middle = start.interpolate(&target, 0.5);
        let photo_point = |v: &Vista| {
            let r = v.rectangulo();
            ((anchor.0 - r.0) / v.escala(), (anchor.1 - r.1) / v.escala())
        };
        let before = photo_point(&start);
        let during = photo_point(&middle);
        assert!(cerca(before.0, during.0) && cerca(before.1, during.1));
        assert_eq!(start.interpolate(&target, 0.0), start);
        assert_eq!(start.interpolate(&target, 1.0), target);
        assert!(middle.escala() > start.escala() && middle.escala() < target.escala());
    }

    #[test]
    fn auto_zoom_enlarges_small_images() {
        let view = Vista::nueva_con_auto((1920, 1080), (16, 16), true, 512.0);
        assert_eq!(view.escala(), 32.0);
        assert!(view.esta_ajustada());
        assert_eq!(view.rectangulo(), (704.0, 284.0, 512.0, 512.0));
        let medium = Vista::nueva_con_auto((1920, 1080), (256, 256), true, 512.0);
        assert_eq!(medium.escala(), 2.0);
        let normal = Vista::nueva_con_auto((1920, 1080), (800, 800), true, 512.0);
        assert_eq!(normal.escala(), 1.0);
        let wide = Vista::nueva_con_auto((1920, 1080), (400, 300), true, 512.0);
        assert_eq!(wide.escala(), 1.28);
        assert_eq!(wide.rectangulo(), (704.0, 348.0, 512.0, 384.0));
        let custom = Vista::nueva_con_auto((1920, 1080), (400, 300), true, 1000.0);
        assert_eq!(custom.escala(), 2.5);
        assert_eq!(custom.rectangulo(), (460.0, 165.0, 1000.0, 750.0));
    }

    #[test]
    fn auto_zoom_respects_window_and_max_scale() {
        let small_window = Vista::nueva_con_auto((300, 300), (16, 16), true, 512.0);
        assert_eq!(small_window.escala(), 18.75);
        assert_eq!(small_window.rectangulo(), (0.0, 0.0, 300.0, 300.0));
        let tiny = Vista::nueva_con_auto((1920, 1080), (8, 8), true, 512.0);
        assert_eq!(tiny.escala(), ESCALA_MAXIMA);
        let disabled = Vista::nueva_con_auto((1920, 1080), (16, 16), true, 0.0);
        assert_eq!(disabled.escala(), 1.0);
    }

    #[test]
    fn auto_zoom_allows_zoom_out_to_100_percent() {
        let mut view = Vista::nueva_con_auto((1920, 1080), (16, 16), true, 512.0);
        view.escalar_en((960.0, 540.0), 1.0);
        assert_eq!(view.escala(), 1.0);
        assert!(!view.esta_ajustada());
        view.ajustar();
        assert_eq!(view.escala(), 32.0);
        assert!(view.esta_ajustada());
    }
}
