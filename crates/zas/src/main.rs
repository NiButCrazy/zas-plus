#![windows_subsystem = "windows"]
//! Zas: abre una foto lo antes posible y deja recorrer su carpeta.
//!
//! `zas [foto] [--reset] [--config archivo.toml] [--no-config] [--efecto ms] [--pintor gdi|traslucido|efecto] [--tiempos archivo.txt]`
//!
//! La configuración del usuario se lee de `%APPDATA%\Zas\config.toml`; `--config` usa otro
//! archivo y `--no-config` arranca con los valores de fábrica. `--reset` restaura la
//! configuración de fábrica, borra el estado guardado en el registro y termina.
//!
//! El primer cuadro se pinta con GDI, que no espera a la tarjeta gráfica. La GPU se prepara
//! después y toma el control para el zoom. El efecto y el fondo traslúcido necesitan al compositor:
//! empiezan con una gráfica provisional, por procesador. `--pintor` ignora las preferencias, para medir.
//! `--efecto` fija la duración del efecto de apertura, o lo apaga con 0, sin mirar la preferencia.
//! `--demora-gpu ms` simula una tarjeta gráfica lenta para arrancar; es para las pruebas.

#[cfg(windows)]
mod actions;
#[cfg(windows)]
mod adelanto;
#[cfg(windows)]
mod apertura;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod compositor;
#[cfg(windows)]
mod dinamico;
#[cfg(windows)]
mod gdi;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod idioma;
#[cfg(windows)]
mod keymap;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod menu_theme;
#[cfg(windows)]
mod preferencias;
#[cfg(windows)]
mod sistema;
#[cfg(windows)]
mod tiempos;
#[cfg(windows)]
#[allow(dead_code)] // 通用 UI 基础库先于具体界面实现，部分接口等待后续定制使用。
mod ui;
#[cfg(windows)]
mod ventana;

#[cfg(windows)]
fn main() {
    #[cfg(target_env = "gnu")]
    zas_nucleo::proteger_la_pila();
    zas_nucleo::usar_sistema(sistema::abrir);
    ventana::ejecutar();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Zas solo funciona en Windows por ahora.");
}
