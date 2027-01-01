#![windows_subsystem = "windows"]
//! Zas: abre una foto lo antes posible y deja recorrer su carpeta.
//!
//! `zas [foto] [--reset] [--config archivo.toml] [--no-config] [--efecto ms] [--pintor gdi|traslucido|efecto] [--tiempos archivo.txt]`
//! `--preparar` 单独使用，供计划任务提前完成系统扫描准备后立即退出。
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

mod actions;
mod adelanto;
mod apertura;
mod app;
mod config_errors_panel;
mod clipboard;
mod compositor;
mod dinamico;
mod exif_panel;
mod extensions;
mod gdi;
mod gpu;
mod idioma;
mod image_transition;
mod keymap;
mod menu;
mod menu_theme;
mod overlay;
mod explorer_sort;
mod preferencias;
mod preload;
mod prepare;
mod sistema;
mod single_instance;
mod tiempos;
#[allow(dead_code)] // 通用 UI 基础库先于具体界面实现，部分接口等待后续定制使用。
mod ui;
mod ventana;
mod viewport_animations;

fn main() {
    if prepare::is_prepare_task() {
        return;
    }
    #[cfg(target_env = "gnu")]
    zas_nucleo::proteger_la_pila();
    zas_nucleo::usar_sistema(sistema::abrir);
    ventana::ejecutar();
}
