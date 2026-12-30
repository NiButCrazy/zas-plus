//! Mide cuánto tarda cualquier visor en mostrar una imagen, visto desde afuera.
//!
//! No usa nada de lo que informe el visor: lo lanza, mira la pantalla y anota el cuadro en el
//! que aparece la zona magenta de la foto de prueba. Todos los visores pasan por la misma vara.

mod medir;
mod muestras;
mod pantalla;
mod visores;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let resultado = medir::ejecutar(&args);
    if let Err(e) = &resultado {
        eprintln!("\nError: {e}");
    }
    // Con doble clic, la consola se cerraría sin dejar leer el resultado.
    if args.is_empty() {
        println!("\nEnter para cerrar.");
        _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(resultado.is_err() as i32);
}
