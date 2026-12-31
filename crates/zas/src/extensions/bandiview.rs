//! BandiView 命令行兼容扩展。
//!
//! Bandizip 传入的参数形如：
//! `/open -p: -cp:1 -select:<压缩包路径>|<包内图片路径> <压缩包路径>`

use std::ffi::OsString;
use std::path::PathBuf;

/// 将 BandiView 参数转换为 Zas 的位置参数：`[压缩包路径, 包内图片路径]` 或 `[压缩包路径]`。
pub fn forward_args(args: &[OsString]) -> Option<Vec<PathBuf>> {
    if !args.iter().any(|arg| eq_ignore_ascii_case(arg, "/open")) {
        return None;
    }

    let mut archive = None;
    for arg in args {
        let text = arg.to_string_lossy();
        if let Some(value) = text.strip_prefix("-select:")
            && let Some((zip_path, entry)) = value.split_once('|')
            && !zip_path.is_empty()
            && !entry.is_empty()
        {
            return Some(vec![PathBuf::from(zip_path), PathBuf::from(entry)]);
        }
        if text.eq_ignore_ascii_case("/open") || text.starts_with('-') || text.starts_with('/') {
            continue;
        }
        archive = Some(PathBuf::from(arg));
    }

    archive.map(|path| vec![path])
}

fn eq_ignore_ascii_case(arg: &OsString, expected: &str) -> bool {
    arg.to_string_lossy().eq_ignore_ascii_case(expected)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn convierte_el_comando_de_bandizip() {
        let archive = r"E:\Pictures\保存的图片\保存的图片.zip";
        let entry = "女生 白色衬衫 耳机 房间 书桌 4k动漫壁纸_彼岸图网.jpg";
        let args = os(&[
            "/open",
            "-p:",
            "-cp:1",
            &format!("-select:{archive}|{entry}"),
            archive,
        ]);
        let forwarded = forward_args(&args).expect("应当识别 BandiView 参数");
        assert_eq!(forwarded, vec![PathBuf::from(archive), PathBuf::from(entry)]);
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
    }
}
