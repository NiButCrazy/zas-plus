//! 快捷键动作的执行：把解析后的 `keymap::Action` 转成具体操作。

use crate::app::App;
use crate::keymap::{self, Action as KeyAction};
use crate::ventana;
use crate::{clipboard, dinamico, preferencias};
use windows::Win32::Foundation::HWND;

/// 执行一个快捷键动作；返回 `None` 表示当前上下文不处理该动作。
pub(crate) fn execute_shortcut(
    hwnd: HWND,
    action: KeyAction,
    repeated: bool,
    point: Option<(f64, f64)>,
    factor: f64,
) -> Option<()> {
    match action {
        KeyAction::Quit => {
            ventana::destruir(hwnd);
            Some(())
        }
        KeyAction::Open => {
            ventana::elegir(hwnd);
            Some(())
        }
        KeyAction::Fullscreen => {
            if repeated {
                return None;
            }
            ventana::alternar_pantalla_completa(hwnd);
            Some(())
        }
        KeyAction::ToggleTitleless => {
            if repeated {
                return None;
            }
            ventana::toggle_titleless(hwnd);
            Some(())
        }
        KeyAction::Move(steps) => {
            let scaled = if factor == 1.0 {
                steps
            } else {
                (steps as f64 * factor).round() as isize
            };
            ventana::con_app(|a| a.mover(scaled, repeated))
        }
        KeyAction::First => ventana::con_app(|a| a.ir_al_extremo(false)),
        KeyAction::Last => ventana::con_app(|a| a.ir_al_extremo(true)),
        KeyAction::Zoom(steps) => ventana::con_app(|a| a.zoom(steps * factor, point)),
        KeyAction::Rotate => {
            if repeated {
                return None;
            }
            ventana::con_app(App::girar)
        }
        KeyAction::Fit => ventana::con_app(App::ajustar),
        KeyAction::ActualSize => ventana::con_app(|a| a.escala_real(None)),
        KeyAction::ToggleScale => ventana::con_app(|a| a.alternar_escala(point)),
        KeyAction::ToggleInfo => {
            if repeated {
                return None;
            }
            ventana::con_app(App::toggle_info_panel)
        }
        KeyAction::Menu => ventana::abrir_menu(hwnd, (-1, -1)),
        KeyAction::OpenWelcome => {
            if ventana::con_app(|a| a.en_bienvenida()) == Some(true) {
                ventana::elegir(hwnd);
                Some(())
            } else {
                None
            }
        }
        KeyAction::CopyFile => {
            if repeated {
                return None;
            }
            let source = current_source()?;
            let path = source.disk_path().to_path_buf();
            // 压缩包内的图片只是虚拟条目，不执行文件复制。
            if source.is_zip() {
                return None;
            }
            let _ = clipboard::copy_file(hwnd, &path);
            Some(())
        }
        KeyAction::CopyPath => {
            if repeated {
                return None;
            }
            let source = current_source()?;
            let path = source.disk_path();
            let _ = clipboard::copy_text(hwnd, path.as_os_str());
            Some(())
        }
        KeyAction::CopyName => {
            if repeated {
                return None;
            }
            let source = current_source()?;
            let name = source.file_name();
            let _ = clipboard::copy_text(hwnd, std::ffi::OsStr::new(&name));
            Some(())
        }
        KeyAction::ShowInFolder => {
            if repeated {
                return None;
            }
            let source = current_source()?;
            // 压缩包条目退化为在资源管理器中定位压缩包本身。
            let path = source.disk_path().to_path_buf();
            let _ = dinamico::show_in_folder(hwnd, &path);
            Some(())
        }
        KeyAction::OpenWith(application) => {
            if repeated {
                return None;
            }
            let source = current_source()?;
            // 外部程序无法直接访问压缩包内虚拟路径。
            if source.is_zip() {
                return None;
            }
            let path = source.disk_path().to_path_buf();
            let _ = dinamico::open_with_app(hwnd, &application, &path);
            Some(())
        }
        KeyAction::OpenConfig => {
            if repeated {
                return None;
            }
            let path = preferencias::archivo_para_editar()?;
            let _ = dinamico::abrir_archivo(hwnd, &path);
            Some(())
        }
        KeyAction::OpenInputConfig => {
            if repeated {
                return None;
            }
            let path = keymap::archivo_para_editar()?;
            let _ = dinamico::abrir_archivo(hwnd, &path);
            Some(())
        }
        KeyAction::OpenConfigDir => {
            if repeated {
                return None;
            }
            let path = preferencias::directorio_para_abrir()?;
            let _ = dinamico::abrir_archivo(hwnd, &path);
            Some(())
        }
        KeyAction::OpenConfigDocs => {
            if repeated {
                return None;
            }
            let path = preferencias::generar_documentacion_configuracion().ok()?;
            let _ = dinamico::abrir_archivo(hwnd, &path);
            Some(())
        }
        KeyAction::OpenInstallDir => {
            if repeated {
                return None;
            }
            let exe = std::env::current_exe().ok()?;
            let dir = exe.parent()?;
            let _ = dinamico::abrir_archivo(hwnd, dir);
            Some(())
        }
        KeyAction::ToggleTitleFullPath => {
            if repeated {
                return None;
            }
            ventana::con_app(App::toggle_title_full_path)
        }
    }
}

use zas_nucleo::ImageSource;

fn current_source() -> Option<ImageSource> {
    ventana::con_app(|a| a.current_source().cloned()).flatten()
}

