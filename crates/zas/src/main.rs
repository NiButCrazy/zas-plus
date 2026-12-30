//! Zas: visor de imágenes nativo para Windows.
//!
//! Un solo proceso, sin instalador obligatorio. Se abre con una foto o con una carpeta.
//! Los atajos y ajustes se leen de archivos de texto junto a la configuración.

mod actions;
mod adelanto;
mod apertura;
mod app;
mod clipboard;
mod compositor;
mod dinamico;
mod gdi;
mod gpu;
mod idioma;
mod image_transition;
mod keymap;
mod menu;
mod menu_theme;
mod overlay;
mod preferencias;
mod preload;
mod sistema;
mod tiempos;
#[allow(dead_code)] // 通用 UI 基础库先于具体界面实现，部分接口等待后续定制使用。
mod ui;
mod ventana;

fn main() {
    #[cfg(target_env = "gnu")]
    zas_nucleo::proteger_la_pila();
    zas_nucleo::usar_sistema(sistema::abrir);
    ventana::ejecutar();
}