#![windows_subsystem = "windows"]
//! BandiView.exe 转发入口。
//!
//! 该程序只负责把 Bandizip 等软件传给 BandiView 的命令行原样转交给 PATH 中的 zas.exe，
//! 真正的参数兼容解析位于 `zas` 的 `extensions::bandiview` 模块。

use std::process::Command;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{PCWSTR, w};

fn show_error(message: &str) {
    let wide: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        _ = MessageBoxW(
            None,
            PCWSTR(wide.as_ptr()),
            w!("Zas"),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Err(err) = Command::new("zas.exe").args(args).spawn() {
        show_error(&format!(
            "未找到 zas.exe，请检查是否已将 Zas 安装目录加入环境变量 PATH。\n\n{err}"
        ));
        std::process::exit(1);
    }
}
