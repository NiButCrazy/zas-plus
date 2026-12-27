//! El logo de la bienvenida. Mismas piezas que `arte/zas-animado.svg`, y las anima macOS.

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSWorkspace};
use objc2_core_foundation::{CFRetained, CGAffineTransform};
use objc2_core_graphics::*;
use objc2_foundation::*;
use objc2_quartz_core::*;
use std::f64::consts::PI;
use std::ptr::null;
use zas_nucleo::marca::{CHISPA, Pose, TOTAL, pose};

/// El dibujo con su aire alrededor. Las letras ocupan 346 × 124.
const MARCO: NSRect = NSRect::new(NSPoint::new(-20.0, -20.0), NSSize::new(386.0, 164.0));
const CENTRO: NSPoint = NSPoint::new(173.0, 62.0);
const TRAZO: f64 = 28.0;
/// Donde queda el punto, en medio de la «a».
const PUNTO: NSPoint = NSPoint::new(176.0, 62.0);

pub struct Logo {
    pub capa: Retained<CALayer>,
}

impl Logo {
    /// Se arma recién cuando hay que mostrarlo: abrir una foto no lo necesita.
    pub fn nuevo() -> Self {
        let blanco = NSColor::whiteColor().CGColor();
        let [r, g, b] = CHISPA.map(|c| c as f64 / 255.0);
        let naranja = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).CGColor();

        // Recorta: el punto entra desde fuera del dibujo.
        let capa = CALayer::layer();
        capa.setGeometryFlipped(true);
        capa.setMasksToBounds(true);
        capa.setBounds(MARCO);
        capa.addSublayer(&rellena(&letra_z(), &blanco));
        capa.addSublayer(&trazada(&letra_s(), &blanco));
        let a = trazada(&letra_a(), &blanco);
        capa.addSublayer(&a);
        let punto = rellena(&circulo(NSPoint::ZERO, 17.0), &naranja);
        punto.setPosition(PUNTO);
        capa.addSublayer(&punto);

        if !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
            animar(&punto, "position.x", |p| PUNTO.x + p.punto_x);
            animar(&punto, "transform.scale.x", |p| p.punto_escala.0);
            animar(&punto, "transform.scale.y", |p| p.punto_escala.1);
            animar(&a, "position.x", |p| p.letra_x);
        }
        Self { capa }
    }

    /// Lo acomoda en una ventana de `ancho` × `alto` puntos. Devuelve a qué altura, desde arriba,
    /// va el centro del texto que lo acompaña.
    pub fn acomodar(&self, ancho: f64, alto: f64) -> f64 {
        let escala = (ancho * 0.6).min(380.0) / MARCO.size.width;
        let medio = alto * 0.44;
        self.capa.setAffineTransform(CGAffineTransform {
            a: escala,
            b: 0.0,
            c: 0.0,
            d: escala,
            tx: 0.0,
            ty: 0.0,
        });
        self.capa.setPosition(NSPoint::new(ancho / 2.0, alto - medio));
        medio + CENTRO.y * escala + 64.0
    }
}

/// Un valor por cuadro de una pantalla de 120 Hz, y al terminar queda como si no hubiera animación.
fn animar(capa: &CALayer, que: &str, valor: impl Fn(Pose) -> f64) {
    let cuadros = (TOTAL * 120.0).ceil() as usize;
    let valores: Vec<_> = (0..=cuadros)
        .map(|i| pose(TOTAL * i as f64 / cuadros as f64).unwrap_or(Pose::QUIETA))
        .map(|p| NSNumber::new_f64(valor(p)))
        .collect();
    let que = NSString::from_str(que);
    let a = CAKeyframeAnimation::animationWithKeyPath(Some(&que));
    let valores = NSArray::from_retained_slice(&valores);
    // Para macOS es un arreglo de cualquier cosa.
    unsafe { a.setValues(Some(valores.cast_unchecked())) };
    a.setDuration(TOTAL);
    capa.addAnimation_forKey(&a, Some(&que));
}

fn rellena(figura: &CGPath, color: &CGColor) -> Retained<CAShapeLayer> {
    let capa = CAShapeLayer::layer();
    capa.setPath(Some(figura));
    capa.setFillColor(Some(color));
    capa
}

fn trazada(figura: &CGPath, color: &CGColor) -> Retained<CAShapeLayer> {
    let capa = CAShapeLayer::layer();
    capa.setPath(Some(figura));
    capa.setFillColor(None);
    capa.setStrokeColor(Some(color));
    capa.setLineWidth(TRAZO);
    capa
}

fn circulo(c: NSPoint, r: f64) -> CFRetained<CGPath> {
    let caja = NSRect::new(NSPoint::new(c.x - r, c.y - r), NSSize::new(2.0 * r, 2.0 * r));
    unsafe { CGPath::with_ellipse_in_rect(caja, null()) }
}

fn letra_z() -> CFRetained<CGMutablePath> {
    let f = CGMutablePath::new();
    linea(
        &f,
        &[
            (4.0, 0.0),
            (96.0, 0.0),
            (96.0, 26.0),
            (38.0, 96.0),
            (96.0, 96.0),
            (96.0, 124.0),
            (0.0, 124.0),
            (0.0, 98.0),
            (58.0, 28.0),
            (4.0, 28.0),
        ],
    );
    CGMutablePath::close_subpath(Some(&f));
    f
}

fn letra_a() -> CFRetained<CGMutablePath> {
    let f = CGMutablePath::new();
    unsafe { CGMutablePath::add_path(Some(&f), null(), Some(&circulo(PUNTO, 48.0))) };
    linea(&f, &[(224.0, 0.0), (224.0, 124.0)]);
    f
}

fn letra_s() -> CFRetained<CGMutablePath> {
    let f = CGMutablePath::new();
    let (arriba, abajo) = (PI * 1.5, PI * 0.5);
    linea(&f, &[(346.0, 14.0), (294.0, 14.0)]);
    unsafe {
        // De arriba abajo: la primera curva por la izquierda y la segunda por la derecha.
        CGMutablePath::add_arc(Some(&f), null(), 294.0, 38.0, 24.0, arriba, abajo, true);
        CGMutablePath::add_arc(Some(&f), null(), 318.0, 86.0, 24.0, arriba, abajo, false);
        CGMutablePath::add_line_to_point(Some(&f), null(), 262.0, 110.0);
    }
    f
}

fn linea(f: &CGMutablePath, puntos: &[(f64, f64)]) {
    for (i, &(x, y)) in puntos.iter().enumerate() {
        unsafe {
            if i == 0 {
                CGMutablePath::move_to_point(Some(f), null(), x, y);
            } else {
                CGMutablePath::add_line_to_point(Some(f), null(), x, y);
            }
        }
    }
}
