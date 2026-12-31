//! ZIP 压缩包读取：中央目录缓存、图片条目枚举与按需解压。

use crate::galeria::ArchiveScope;
use crate::image_source::ImageSource;
use crate::foto::{Error, MAX_ARCHIVO};
use crate::{Paso, Permiso};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// ZIP 中央目录中的一个图片条目信息。
#[derive(Clone, Debug)]
pub struct ZipEntry {
    /// 规范化后的包内路径，始终使用 `/`。
    pub name: String,
    /// 解压后的未压缩大小。
    pub size: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Clone)]
struct CacheItem {
    huella: Option<(SystemTime, u64)>,
    entradas: Arc<Vec<ZipEntry>>,
    archive: Arc<Mutex<zip::ZipArchive<std::fs::File>>>,
}

fn cache() -> &'static Mutex<HashMap<PathBuf, CacheItem>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CacheItem>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn archive_fingerprint(archivo: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(archivo).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn is_image_extension(nombre: &str) -> bool {
    let extension = Path::new(nombre).extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| crate::EXTENSIONES.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// 规范化用户在命令行输入的包内相对路径。
pub fn normalize_entry(texto: &str) -> String {
    let mut s = texto.replace('\\', "/");
    while let Some(resto) = s.strip_prefix("./") {
        s = resto.to_string();
    }
    while let Some(resto) = s.strip_prefix('/') {
        s = resto.to_string();
    }
    s
}

fn convert_date(fecha: zip::DateTime) -> Option<SystemTime> {
    let (y, m, d) = (fecha.year() as i64, fecha.month() as i64, fecha.day() as i64);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // 使用 Howard Hinnant 的 civil_from_days 逆算法，把公历日期换算为 Unix 天数。
    let y2 = y - if m <= 2 { 1 } else { 0 };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400
        + fecha.hour() as i64 * 3600
        + fecha.minute() as i64 * 60
        + fecha.second() as i64;
    if secs < 0 {
        return None;
    }
    UNIX_EPOCH.checked_add(Duration::from_secs(secs as u64))
}

fn error_zip(e: zip::result::ZipError) -> Error {
    match e {
        zip::result::ZipError::Io(io) => match io.kind() {
            std::io::ErrorKind::NotFound => Error::NoEsta,
            std::io::ErrorKind::PermissionDenied => Error::SinPermiso,
            _ => Error::Lectura(io.to_string()),
        },
        otro => Error::Lectura(otro.to_string()),
    }
}

/// 判断文件是否能作为 ZIP 中央目录打开。
pub fn is_zip_archive(archivo: &Path) -> bool {
    std::fs::File::open(archivo)
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .is_some()
}

fn has_zip_extension(archivo: &Path) -> bool {
    let ext = archivo.extension().and_then(|e| e.to_str()).unwrap_or("");
    ext.eq_ignore_ascii_case("zip")
        || ext.eq_ignore_ascii_case("cbz")
        || ext.eq_ignore_ascii_case("jar")
        || ext.eq_ignore_ascii_case("zipx")
}

fn has_image_extension(archivo: &Path) -> bool {
    archivo
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| crate::EXTENSIONES.iter().any(|x| ext.eq_ignore_ascii_case(x)))
}

/// 将单个路径解析为打开来源；ZIP 容器默认选中第一张可识别图片。
pub fn source_from_path(path: &Path) -> ImageSource {
    let absoluto = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    // 普通图片走无额外文件 I/O 的快路径，避免冷启动时探测 ZIP 中央目录。
    if has_image_extension(&absoluto) {
        return ImageSource::File(absoluto);
    }
    if std::fs::metadata(&absoluto).is_ok_and(|m| m.is_file())
        && (has_zip_extension(&absoluto) || is_zip_archive(&absoluto))
        && let Ok(lista) = list_images(&absoluto)
        && let Some(primera) = lista.first()
    {
        return ImageSource::from_zip(absoluto, primera.name.clone());
    }
    ImageSource::File(absoluto)
}

/// 根据命令行位置参数解析打开来源与初始 ZIP 浏览范围。
/// 单个参数为 ZIP 时默认打开第一张可识别图片并整包浏览。
pub fn source_from_args(posicionales: &[PathBuf]) -> Option<(ImageSource, ArchiveScope)> {
    if posicionales.len() >= 2 {
        let primero = &posicionales[posicionales.len() - 2];
        let segundo = &posicionales[posicionales.len() - 1];
        let absoluto = std::path::absolute(primero).unwrap_or_else(|_| primero.clone());
        if std::fs::metadata(&absoluto).is_ok_and(|m| m.is_file())
            && (has_zip_extension(&absoluto) || is_zip_archive(&absoluto))
        {
            let entrada = normalize_entry(&segundo.to_string_lossy());
            if !entrada.is_empty() {
                return Some((
                    ImageSource::from_zip(absoluto, entrada),
                    ArchiveScope::Folder,
                ));
            }
        }
    }
    let source = posicionales.last().map(|p| source_from_path(p))?;
    let scope = if source.is_zip() {
        ArchiveScope::Archive
    } else {
        ArchiveScope::Folder
    };
    Some((source, scope))
}

/// 打开并缓存已解析的 ZIP 中央目录；文件指纹变化时重新解析。
fn open_archive(
    archivo: &Path,
) -> Result<(Arc<Vec<ZipEntry>>, Arc<Mutex<zip::ZipArchive<std::fs::File>>>), Error> {
    let huella = archive_fingerprint(archivo);
    if let Ok(cache) = cache().lock()
        && let Some(item) = cache.get(archivo)
        && item.huella == huella
    {
        return Ok((item.entradas.clone(), item.archive.clone()));
    }
    let file = std::fs::File::open(archivo).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Error::NoEsta,
        std::io::ErrorKind::PermissionDenied => Error::SinPermiso,
        _ => Error::Lectura(e.to_string()),
    })?;
    let mut zip = zip::ZipArchive::new(file).map_err(error_zip)?;
    let mut entradas = Vec::new();
    for i in 0..zip.len() {
        let Ok(item) = zip.by_index(i) else { continue };
        if !item.is_file() {
            continue;
        }
        let name = normalize_entry(item.name());
        if !is_image_extension(&name) {
            continue;
        }
        let modified = item.last_modified().and_then(convert_date);
        entradas.push(ZipEntry { name, size: item.size(), modified });
    }
    let entradas = Arc::new(entradas);
    let archive = Arc::new(Mutex::new(zip));
    if let Ok(mut cache) = cache().lock() {
        cache.insert(
            archivo.to_path_buf(),
            CacheItem { huella, entradas: entradas.clone(), archive: archive.clone() },
        );
    }
    Ok((entradas, archive))
}

/// 枚举压缩包内所有图片条目，并缓存中央目录结果。
pub fn list_images(archivo: &Path) -> Result<Arc<Vec<ZipEntry>>, Error> {
    open_archive(archivo).map(|(entradas, _)| entradas)
}

fn lock_archive<'a>(
    archive: &'a Mutex<zip::ZipArchive<std::fs::File>>,
) -> Result<std::sync::MutexGuard<'a, zip::ZipArchive<std::fs::File>>, Error> {
    archive
        .lock()
        .map_err(|_| Error::Lectura("ZIP 缓存锁异常".to_string()))
}

/// 查询单个条目的未压缩大小与修改时间。
pub fn entry_metadata(archivo: &Path, entrada: &str) -> Option<(u64, Option<SystemTime>)> {
    let (_, archive) = open_archive(archivo).ok()?;
    let mut zip = lock_archive(&archive).ok()?;
    let entry = find_entry(&mut zip, &normalize_entry(entrada))?;
    Some((entry.size(), entry.last_modified().and_then(convert_date)))
}

fn entry_index<R: Read + std::io::Seek>(
    zip: &zip::ZipArchive<R>,
    entrada: &str,
) -> Option<usize> {
    if let Some(i) = zip.index_for_name(entrada) {
        return Some(i);
    }
    // 找不到时按大小写不敏感回退，适配 Windows 用户习惯。
    let nombre = zip.file_names().find(|n| n.eq_ignore_ascii_case(entrada))?;
    zip.index_for_name(nombre)
}

fn find_entry<'a, R: Read + std::io::Seek>(
    zip: &'a mut zip::ZipArchive<R>,
    entrada: &str,
) -> Option<zip::read::ZipFile<'a, R>> {
    let i = entry_index(zip, entrada)?;
    zip.by_index(i).ok()
}

/// 读取并解压单个 ZIP 条目到内存，复用已缓存的中央目录。
pub fn read_entry(
    archivo: &Path,
    entrada: &str,
    permiso: Permiso,
) -> Result<Vec<u8>, Error> {
    let (_, archive) = open_archive(archivo)?;
    let normalizada = normalize_entry(entrada);
    let (encrypted, size) = {
        let mut zip = lock_archive(&archive)?;
        let item = find_entry(&mut zip, &normalizada).ok_or(Error::NoEsta)?;
        (item.encrypted(), item.size())
    };
    if encrypted {
        return Err(Error::Lectura("不支持加密的 ZIP 条目".to_string()));
    }
    if size > MAX_ARCHIVO {
        return Err(Error::Danada);
    }
    if !permiso(Paso::Leer(size as usize)) {
        return Err(Error::Cancelada);
    }
    let mut zip = lock_archive(&archive)?;
    let mut item = find_entry(&mut zip, &normalizada).ok_or(Error::NoEsta)?;
    let mut datos = Vec::new();
    datos.try_reserve_exact(size as usize).map_err(|e| Error::Lectura(e.to_string()))?;
    item.by_ref()
        .take(MAX_ARCHIVO.saturating_add(1))
        .read_to_end(&mut datos)
        .map_err(|e| Error::Lectura(e.to_string()))?;
    if datos.len() as u64 > MAX_ARCHIVO {
        return Err(Error::Danada);
    }
    Ok(datos)
}

/// 读取条目字节供 EXIF 等只读元数据用途使用。
pub fn read_entry_full(archivo: &Path, entrada: &str) -> Option<Vec<u8>> {
    read_entry(archivo, entrada, &|_| true).ok()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::galeria::{ArchiveScope, Galeria, SortMode, SortSpec};
    use std::io::Write;

    fn crear_zip(nombre: &str) -> PathBuf {
        let ruta = std::env::temp_dir().join(format!("zas-zip-{nombre}-{}.zip", std::process::id()));
        let file = std::fs::File::create(&ruta).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        for (entrada, datos) in [
            ("root.png", b"root".as_slice()),
            ("sub/a.jpg", b"uno".as_slice()),
            ("sub/b.PNG", b"dos".as_slice()),
            ("sub/notas.txt", b"texto".as_slice()),
            ("otra/c.webp", b"tres".as_slice()),
        ] {
            writer.start_file(entrada, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(datos).unwrap();
        }
        writer.finish().unwrap();
        ruta
    }

    #[test]
    fn lista_y_lee_entradas_de_zip() {
        let zip = crear_zip("leer");
        let lista = list_images(&zip).unwrap();
        let names: Vec<_> = lista.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["root.png", "sub/a.jpg", "sub/b.PNG", "otra/c.webp"]);

        let datos = read_entry(&zip, "sub\\a.jpg", &|_| true).unwrap();
        assert_eq!(datos, b"uno");
        // 大小写不敏感回退。
        assert_eq!(read_entry(&zip, "SUB/A.JPG", &|_| true).unwrap(), b"uno");
        assert!(matches!(read_entry(&zip, "sub/falta.png", &|_| true), Err(Error::NoEsta)));

        let args = vec![zip.clone(), PathBuf::from("sub\\a.jpg")];
        assert_eq!(
            source_from_args(&args),
            Some((
                ImageSource::Zip { archive: zip.clone(), entry: "sub/a.jpg".into() },
                ArchiveScope::Folder,
            ))
        );
        // 只传压缩包时不带包内路径，默认选中枚举到的第一张可识别图片并整包浏览。
        assert_eq!(
            source_from_args(&[zip.clone()]),
            Some((
                ImageSource::Zip { archive: zip.clone(), entry: "root.png".into() },
                ArchiveScope::Archive,
            ))
        );
        std::fs::remove_file(zip).unwrap();
    }

    #[test]
    fn primera_imagen_zip_respeta_orden_natural() {
        let zip = crear_zip("primera");
        let normal = SortSpec::for_mode(SortMode::Default, false);
        assert_eq!(
            Galeria::first_zip_entry(&zip, &normal).as_deref(),
            Some("otra/c.webp")
        );
        let invertido = SortSpec::for_mode(SortMode::Default, true);
        assert_eq!(
            Galeria::first_zip_entry(&zip, &invertido).as_deref(),
            Some("sub/b.PNG")
        );
        std::fs::remove_file(zip).unwrap();
    }

    #[test]
    fn reutiliza_y_invalida_cache_del_archivo() {
        let zip = crear_zip("cache");
        assert!(list_images(&zip).is_ok());
        assert_eq!(entry_metadata(&zip, "sub/a.jpg").unwrap().0, 3);
        assert_eq!(read_entry(&zip, "sub/a.jpg", &|_| true).unwrap(), b"uno");

        // 替换压缩包后指纹变化，应重新解析中央目录并读到新内容。
        std::fs::remove_file(&zip).unwrap();
        let file = std::fs::File::create(&zip).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer.start_file("sub/a.jpg", zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"contenido-nuevo").unwrap();
        writer.finish().unwrap();

        assert_eq!(read_entry(&zip, "sub/a.jpg", &|_| true).unwrap(), b"contenido-nuevo");
        assert_eq!(entry_metadata(&zip, "sub/a.jpg").unwrap().0, 15);
        std::fs::remove_file(zip).unwrap();
    }

    #[test]
    fn zip_source_route_through_loader() {
        let zip = std::env::temp_dir().join(format!("zas-zip-foto-{}.zip", std::process::id()));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 4, image::Rgb([1, 2, 3])))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let file = std::fs::File::create(&zip).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer.start_file("dir/foto.png", zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(png.get_ref()).unwrap();
        writer.finish().unwrap();

        let source = ImageSource::from_zip(zip.clone(), "dir/foto.png");
        let background = crate::AlphaBackground::solid([0, 0, 0]);
        let foto = crate::foto::open_source_with_background(
            &source,
            (4, 4),
            background,
            0,
            1,
            &|_| true,
        )
        .unwrap();
        assert_eq!(foto.original, (8, 4));
        let entera =
            crate::foto::open_source_full_with_background(&source, 64, background, 0, &|_| true).unwrap();
        assert_eq!(entera.original, (8, 4));
        std::fs::remove_file(zip).unwrap();
    }

    #[test]
    fn galeria_zip_distingue_carpeta_y_archivo_completo() {
        let zip = crear_zip("galeria");
        let spec = SortSpec::for_mode(SortMode::Default, false);
        let carpeta = Galeria::from_zip_with_sort(&zip, "sub/a.jpg", ArchiveScope::Folder, &spec);
        assert_eq!(carpeta.posicion(), (1, 2));
        let nombres: Vec<_> = carpeta.sources().iter().map(|f| f.file_name()).collect();
        assert_eq!(nombres, ["a.jpg", "b.PNG"]);

        let entero = Galeria::from_zip_with_sort(&zip, "SUB/A.JPG", ArchiveScope::Archive, &spec);
        assert_eq!(entero.posicion().1, 4);
        assert_eq!(entero.actual(), &ImageSource::from_zip(zip.clone(), "sub/a.jpg"));
        // Explorer 模式在 ZIP 内回退为默认名称排序。
        let explorer = SortSpec::for_mode(SortMode::Explorer, false);
        let mut g = Galeria::from_zip_with_sort(&zip, "sub/a.jpg", ArchiveScope::Folder, &explorer);
        g.reorder(&explorer);
        assert_eq!(g.actual().file_name(), "a.jpg");
        std::fs::remove_file(zip).unwrap();
    }
}


