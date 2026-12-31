//! 读取图片中的常用 EXIF 拍摄参数；无 EXIF、格式不支持或数据损坏时返回空结果。

use exif::{In, Reader, Tag};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// 面板展示所需的常用 EXIF 字段，值均已格式化为可读文本。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExifData {
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub taken: Option<String>,
    pub aperture: Option<String>,
    pub shutter: Option<String>,
    pub iso: Option<String>,
    pub focal_length: Option<String>,
    pub exposure_bias: Option<String>,
}

impl ExifData {
    pub fn is_empty(&self) -> bool {
        self.camera.is_none()
            && self.lens.is_none()
            && self.taken.is_none()
            && self.aperture.is_none()
            && self.shutter.is_none()
            && self.iso.is_none()
            && self.focal_length.is_none()
            && self.exposure_bias.is_none()
    }
}

/// 从图片文件或 ZIP 条目读取 EXIF；ZIP 条目会解压该条目到内存后解析。
pub fn read_source(source: &crate::ImageSource) -> Option<ExifData> {
    match source {
        crate::ImageSource::File(ruta) => leer(ruta),
        crate::ImageSource::Zip { archive, entry } => {
            let datos = crate::zip_source::read_entry_full(archive, entry)?;
            let mut lector = std::io::Cursor::new(datos);
            let exif = Reader::new().read_from_container(&mut lector).ok()?;
            let datos = ExifData {
                camera: camera(&exif),
                lens: texto(&exif, Tag::LensModel),
                taken: texto(&exif, Tag::DateTimeOriginal)
                    .or_else(|| texto(&exif, Tag::DateTime)),
                aperture: texto_con_unidad(&exif, Tag::FNumber),
                shutter: texto_con_unidad(&exif, Tag::ExposureTime),
                iso: texto(&exif, Tag::PhotographicSensitivity),
                focal_length: texto_con_unidad(&exif, Tag::FocalLength),
                exposure_bias: texto_con_unidad(&exif, Tag::ExposureBiasValue),
            };
            (!datos.is_empty()).then_some(datos)
        }
    }
}

/// 从图片文件读取 EXIF；只读取容器中的元数据，不执行完整解码。
pub fn leer(ruta: &Path) -> Option<ExifData> {
    let archivo = File::open(ruta).ok()?;
    let mut lector = BufReader::new(archivo);
    let exif = Reader::new().read_from_container(&mut lector).ok()?;
    let datos = ExifData {
        camera: camera(&exif),
        lens: texto(&exif, Tag::LensModel),
        taken: texto(&exif, Tag::DateTimeOriginal).or_else(|| texto(&exif, Tag::DateTime)),
        aperture: texto_con_unidad(&exif, Tag::FNumber),
        shutter: texto_con_unidad(&exif, Tag::ExposureTime),
        iso: texto(&exif, Tag::PhotographicSensitivity),
        focal_length: texto_con_unidad(&exif, Tag::FocalLength),
        exposure_bias: texto_con_unidad(&exif, Tag::ExposureBiasValue),
    };
    (!datos.is_empty()).then_some(datos)
}

fn campo<'a>(exif: &'a exif::Exif, tag: Tag) -> Option<&'a exif::Field> {
    exif.get_field(tag, In::PRIMARY)
        .or_else(|| exif.fields().find(|field| field.tag == tag))
}

fn texto(exif: &exif::Exif, tag: Tag) -> Option<String> {
    let valor = campo(exif, tag)?.display_value().to_string();
    limpiar(&valor)
}

fn texto_con_unidad(exif: &exif::Exif, tag: Tag) -> Option<String> {
    let valor = campo(exif, tag)?.display_value().with_unit(exif).to_string();
    limpiar(&valor)
}

fn limpiar(valor: &str) -> Option<String> {
    let texto = valor.trim().trim_matches('"').trim();
    (!texto.is_empty()).then(|| texto.to_string())
}

fn camera(exif: &exif::Exif) -> Option<String> {
    combinar_camera(texto(exif, Tag::Make), texto(exif, Tag::Model))
}

fn combinar_camera(marca: Option<String>, modelo: Option<String>) -> Option<String> {
    match (marca, modelo) {
        (Some(marca), Some(modelo)) => {
            if modelo.to_lowercase().starts_with(&marca.to_lowercase()) {
                Some(modelo)
            } else {
                Some(format!("{marca} {modelo}"))
            }
        }
        (None, Some(modelo)) => Some(modelo),
        (Some(marca), None) => Some(marca),
        (None, None) => None,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::fs;

    #[test]
    fn archivo_sin_exif_devuelve_vacio() {
        let ruta = std::env::temp_dir().join(format!("zas-exif-{}.bin", std::process::id()));
        fs::write(&ruta, b"no es una imagen").unwrap();
        assert!(leer(&ruta).is_none());
        let _ = fs::remove_file(ruta);
    }

    #[test]
    fn combina_marca_y_modelo_sin_repetir() {
        let par = |a: Option<&str>, b: Option<&str>| {
            combinar_camera(a.map(str::to_string), b.map(str::to_string))
        };
        assert_eq!(par(Some("Canon"), Some("Canon EOS R5")), Some("Canon EOS R5".into()));
        assert_eq!(par(Some("Sony"), Some("ILCE-7M4")), Some("Sony ILCE-7M4".into()));
        assert_eq!(par(None, Some("ILCE-7M4")), Some("ILCE-7M4".into()));
        assert_eq!(par(Some("Sony"), None), Some("Sony".into()));
        assert_eq!(par(None, None), None);
    }
}

