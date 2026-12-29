//! Abre cada SVG que se le pase y cuenta cuánto tarda. Con ZAS_PNG=carpeta, además lo guarda.
use std::time::Instant;
use zas_nucleo::{abrir, nucleos};

fn main() {
    let carpeta = std::env::var("ZAS_PNG").ok();
    for ruta in std::env::args().skip(1) {
        let t = Instant::now();
        let r = abrir(ruta.as_ref(), (2560, 1440), [24; 3], nucleos());
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        match r {
            Ok(f) => {
                println!("{ms:8.1} ms  {}x{}  {ruta}", f.mapa.ancho, f.mapa.alto);
                if let Some(c) = &carpeta {
                    let mut rgba = f.mapa.bgrx;
                    rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
                    let nombre = ruta.replace('/', "_");
                    let (w, h) = (f.mapa.ancho as u32, f.mapa.alto as u32);
                    image::save_buffer(
                        format!("{c}/{nombre}.png"),
                        &rgba,
                        w,
                        h,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                }
            }
            Err(e) => println!("{ms:8.1} ms  {e:?}  {ruta}"),
        }
    }
}
