//! BandiView 命令行兼容扩展。
//!
//! Bandizip 调用外部图片查看器时会传入类似：
//! `/open -p: -cp:1 -select:<压缩包路径>\<包内图片路径> <压缩包路径>`
//! 这里把 `-select:` 拆成压缩包和包内相对路径，再交给 Zas 现有的压缩包打开逻辑。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// 将 BandiView 风格参数转换为 Zas 的位置参数。
/// 识别成功时返回 `[压缩包路径, 包内图片路径]` 或 `[压缩包路径]`。
pub fn forward_args(args: &[OsString]) -> Option<Vec<PathBuf>> {
    let has_open = args.iter().any(|arg| eq_ignore_ascii_case(arg, "/open"));
    if !has_open {
        return None;
    }

    let mut selected: Option<PathBuf> = None;
    let mut positional: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let text = arg.to_string_lossy();
        if text.eq_ignore_ascii_case("/open") {
            i += 1;
            continue;
        }
        if let Some(value) = strip_prefix_ignore_ascii_case(&text, "-select:") {
            if !value.is_empty() {
                selected = Some(PathBuf::from(value));
            }
            i += 1;
            continue;
        }
        if text.eq_ignore_ascii_case("-select") {
            if let Some(value) = args.get(i + 1) {
                selected = Some(PathBuf::from(value));
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        // 忽略 BandiView 的其他选项，例如 `-p:`、`-cp:1`。
        if text.starts_with('-') || text.starts_with('/') {
            i += 1;
            continue;
        }
        positional.push(PathBuf::from(arg));
        i += 1;
    }

    let archive = positional.last().cloned();
    if let (Some(archive), Some(selected)) = (archive.as_ref(), selected.as_ref())
        && let Some(entry) = split_archive_entry(selected, archive)
    {
        return Some(vec![archive.clone(), entry]);
    }
    if let Some(archive) = archive {
        return Some(vec![archive]);
    }
    selected.map(|entry| vec![entry])
}

fn eq_ignore_ascii_case(arg: &OsString, expected: &str) -> bool {
    arg.to_string_lossy().eq_ignore_ascii_case(expected)
}

fn strip_prefix_ignore_ascii_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if text.len() >= prefix.len() && text.is_char_boundary(prefix.len()) {
        let (head, tail) = text.split_at(prefix.len());
        if head.eq_ignore_ascii_case(prefix) {
            return Some(tail);
        }
    }
    None
}

/// 从 `-select:` 的完整路径中拆出包内相对路径。
/// 同时兼容正反斜杠，并按 ASCII 大小写不敏感比较压缩包路径前缀。
fn split_archive_entry(selected: &Path, archive: &Path) -> Option<PathBuf> {
    let selected = selected.to_string_lossy().replace('/', "\\");
    let archive = archive.to_string_lossy().replace('/', "\\");
    let archive = archive.trim_end_matches('\\');
    if archive.is_empty() || selected.len() <= archive.len() + 1 {
        return None;
    }
    let selected_bytes = selected.as_bytes();
    let archive_bytes = archive.as_bytes();
    if !selected_bytes[..archive.len()].eq_ignore_ascii_case(archive_bytes) {
        return None;
    }
    if !matches!(selected_bytes[archive.len()], b'\\' | b'/') {
        return None;
    }
    let relative = selected[archive.len() + 1..].trim_start_matches(['\\', '/']);
    if relative.is_empty() {
        None
    } else {
        Some(PathBuf::from(relative))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn convierte_el_comando_de_bandizip() {
        let archive =
            r"D:\MC\community\.minecraft\versions\Development\mods\[AE2无线终端] ae2wtlib-15.3.3-forge.jar";
        let selected = format!(r"{archive}\icon.png");
        let args = os(&["/open", "-p:", "-cp:1", &format!("-select:{selected}"), archive]);
        let forwarded = forward_args(&args).expect("应当识别 BandiView 参数");
        assert_eq!(forwarded, vec![PathBuf::from(archive), PathBuf::from("icon.png")]);
    }

    #[test]
    fn acepta_select_en_dos_argumentos_y_barras_inclinadas() {
        let args = os(&[
            "/open",
            "-select",
            r"d:/mods/demo.jar/sub/dir/logo.PNG",
            r"D:\mods\demo.jar",
        ]);
        let forwarded = forward_args(&args).expect("应当识别 BandiView 参数");
        assert_eq!(
            forwarded,
            vec![PathBuf::from(r"D:\mods\demo.jar"), PathBuf::from("sub/dir/logo.PNG")]
        );
    }

    #[test]
    fn solo_archivo_sin_select_abre_el_archivo_completo() {
        let args = os(&["/open", "-p:", "-cp:1", r"D:\mods\demo.jar"]);
        let forwarded = forward_args(&args).expect("应当识别 BandiView 参数");
        assert_eq!(forwarded, vec![PathBuf::from(r"D:\mods\demo.jar")]);
    }

    #[test]
    fn no_intercepta_argumentos_normales_de_zas() {
        assert!(forward_args(&os(&[r"E:\Pictures\demo.png"])).is_none());
        assert!(forward_args(&os(&["--no-config", r"E:\Pictures\demo.png"])).is_none());
        assert!(forward_args(&os(&["--pintor", "gdi"])).is_none());
    }
}
