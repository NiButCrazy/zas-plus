//! 通过 Windows Shell 属性系统读取资源管理器排序相关属性，保证“跟随资源管理器”的排序结果一致。

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Variant::{
    VT_BSTR, VT_FILETIME, VT_I4, VT_INT, VT_LPWSTR, VT_UINT, VT_UI4, VT_VECTOR,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    GETPROPERTYSTOREFLAGS, IPropertyStore, SHGetPropertyStoreFromParsingName,
};
use windows::core::{GUID, PCWSTR};

const FMTID_ITEM_DATE: GUID = GUID::from_u128(0xF7DB74B4_4287_4103_AFBA_F1B13DCD75CF);
const FMTID_LEGACY_SUMMARY: GUID = GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9);
const FMTID_PHOTO: GUID = GUID::from_u128(0x14B81DA1_0135_4D31_96D9_6CBFC9671A99);
const FMTID_IMAGE: GUID = GUID::from_u128(0x6444048F_4C8B_11D1_8B70_080036B11A03);
const FMTID_RATING: GUID = GUID::from_u128(0x64440492_4C8B_11D1_8B70_080036B11A03);

const KEY_ITEM_DATE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_ITEM_DATE, pid: 100 };
const KEY_KEYWORDS: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_LEGACY_SUMMARY, pid: 5 };
const KEY_DATE_TAKEN: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_PHOTO, pid: 36867 };
const KEY_DIMENSIONS: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_IMAGE, pid: 13 };
const KEY_RATING: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_RATING, pid: 9 };

/// 当前排序需要读取哪些 Shell 属性。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ShellNeeds {
    pub item_date: bool,
    pub keywords: bool,
    pub date_taken: bool,
    pub dimensions: bool,
    pub rating: bool,
}

impl ShellNeeds {
    pub(crate) fn any(self) -> bool {
        self.item_date || self.keywords || self.date_taken || self.dimensions || self.rating
    }
}

/// 已读取并缓存的 Shell 属性；外层 `None` 表示尚未读取，内层 `None` 表示属性不存在。
#[derive(Clone, Default)]
pub(crate) struct ShellSortValues {
    pub item_date: Option<Option<SystemTime>>,
    pub keywords: Option<Option<Vec<u16>>>,
    pub date_taken: Option<Option<SystemTime>>,
    pub dimensions: Option<Option<Vec<u16>>>,
    pub rating: Option<Option<u32>>,
}

impl ShellSortValues {
    fn has_missing(&self, needs: ShellNeeds) -> bool {
        (needs.item_date && self.item_date.is_none())
            || (needs.keywords && self.keywords.is_none())
            || (needs.date_taken && self.date_taken.is_none())
            || (needs.dimensions && self.dimensions.is_none())
            || (needs.rating && self.rating.is_none())
    }

    pub(crate) fn mark_missing(&mut self, needs: ShellNeeds) {
        if needs.item_date && self.item_date.is_none() {
            self.item_date = Some(None);
        }
        if needs.keywords && self.keywords.is_none() {
            self.keywords = Some(None);
        }
        if needs.date_taken && self.date_taken.is_none() {
            self.date_taken = Some(None);
        }
        if needs.dimensions && self.dimensions.is_none() {
            self.dimensions = Some(None);
        }
        if needs.rating && self.rating.is_none() {
            self.rating = Some(None);
        }
    }
}

/// 读取 Shell 属性的上下文；构造时初始化一次 COM，离开作用域时自动收尾。
pub(crate) struct ShellPropertyReader {
    _com: ComGuard,
}

impl ShellPropertyReader {
    pub(crate) fn new() -> Self {
        Self { _com: ComGuard::init() }
    }

    /// 按需补齐文件缺失的属性值；读取失败或属性不存在时记为 `None`，避免重复打开文件。
    pub(crate) fn fill(&self, path: &Path, values: &mut ShellSortValues, needs: ShellNeeds) {
        if !needs.any() || !values.has_missing(needs) {
            return;
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let store: IPropertyStore = match unsafe {
            SHGetPropertyStoreFromParsingName(
                PCWSTR(wide.as_ptr()),
                None,
                GETPROPERTYSTOREFLAGS(0),
            )
        } {
            Ok(store) => store,
            Err(_) => {
                values.mark_missing(needs);
                return;
            }
        };
        if needs.item_date && values.item_date.is_none() {
            values.item_date = Some(read_filetime(&store, &KEY_ITEM_DATE));
        }
        if needs.keywords && values.keywords.is_none() {
            values.keywords = Some(read_keywords(&store, &KEY_KEYWORDS));
        }
        if needs.date_taken && values.date_taken.is_none() {
            values.date_taken = Some(read_filetime(&store, &KEY_DATE_TAKEN));
        }
        if needs.dimensions && values.dimensions.is_none() {
            values.dimensions = Some(read_string(&store, &KEY_DIMENSIONS));
        }
        if needs.rating && values.rating.is_none() {
            values.rating = Some(read_rating(&store, &KEY_RATING));
        }
    }
}

fn read_value<T>(
    store: &IPropertyStore,
    key: &PROPERTYKEY,
    extract: impl FnOnce(&PROPVARIANT) -> Option<T>,
) -> Option<T> {
    let mut value = unsafe { store.GetValue(key) }.ok()?;
    let result = extract(&value);
    unsafe {
        let _ = PropVariantClear(&mut value);
    }
    result
}

fn read_filetime(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<SystemTime> {
    read_value(store, key, |value| {
        let inner = unsafe { &*value.Anonymous.Anonymous };
        if inner.vt != VT_FILETIME {
            return None;
        }
        let filetime = unsafe { inner.Anonymous.filetime };
        filetime_to_system_time(filetime)
    })
}

fn read_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<Vec<u16>> {
    read_value(store, key, |value| prop_string(value).map(|text| wide_null(&text)))
}

fn read_keywords(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<Vec<u16>> {
    read_value(store, key, |value| {
        let inner = unsafe { &*value.Anonymous.Anonymous };
        if inner.vt.0 == (VT_VECTOR.0 | VT_LPWSTR.0) {
            let list = unsafe { inner.Anonymous.calpwstr };
            if list.cElems == 0 || list.pElems.is_null() {
                return None;
            }
            let mut parts = Vec::new();
            for index in 0..list.cElems as usize {
                let item = unsafe { *list.pElems.add(index) };
                if item.0.is_null() {
                    continue;
                }
                if let Ok(text) = unsafe { item.to_string() } {
                    let text = text.trim();
                    if !text.is_empty() {
                        parts.push(text.to_string());
                    }
                }
            }
            if parts.is_empty() {
                return None;
            }
            return Some(wide_null(&parts.join("; ")));
        }
        prop_string(value).filter(|text| !text.trim().is_empty()).map(|text| wide_null(&text))
    })
}

fn read_rating(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<u32> {
    read_value(store, key, |value| {
        let inner = unsafe { &*value.Anonymous.Anonymous };
        let rating = match inner.vt {
            VT_UI4 | VT_UINT => unsafe { inner.Anonymous.ulVal },
            VT_I4 => unsafe { inner.Anonymous.lVal.max(0) as u32 },
            VT_INT => unsafe { inner.Anonymous.lVal.max(0) as u32 },
            _ => return None,
        };
        (rating > 0).then_some(rating)
    })
}

fn prop_string(value: &PROPVARIANT) -> Option<String> {
    let inner = unsafe { &*value.Anonymous.Anonymous };
    if inner.vt == VT_LPWSTR {
        let text = unsafe { inner.Anonymous.pwszVal };
        if text.0.is_null() {
            return None;
        }
        return unsafe { text.to_string() }.ok();
    }
    if inner.vt == VT_BSTR {
        let text: &windows::core::BSTR = unsafe { &inner.Anonymous.bstrVal };
        let text = String::from_utf16_lossy(text);
        return (!text.is_empty()).then_some(text);
    }
    None
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn filetime_to_system_time(filetime: FILETIME) -> Option<SystemTime> {
    let ticks = ((filetime.dwHighDateTime as u64) << 32) | filetime.dwLowDateTime as u64;
    const EPOCH_TICKS: i128 = 116_444_736_000_000_000;
    let delta = ticks as i128 - EPOCH_TICKS;
    let duration = Duration::from_nanos((delta.unsigned_abs() * 100).try_into().ok()?);
    if delta >= 0 {
        UNIX_EPOCH.checked_add(duration)
    } else {
        UNIX_EPOCH.checked_sub(duration)
    }
}

/// 确保调用期间 COM 已初始化；如果是本对象初始化的，离开作用域时负责反初始化。
struct ComGuard(bool);

impl ComGuard {
    fn init() -> Self {
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        Self(initialized)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_filetime_to_expected_unix_epoch() {
        let epoch_ticks: u64 = 116_444_736_000_000_000;
        let epoch = filetime_to_system_time(FILETIME {
            dwLowDateTime: epoch_ticks as u32,
            dwHighDateTime: (epoch_ticks >> 32) as u32,
        });
        assert_eq!(epoch, Some(UNIX_EPOCH));

        let before = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
        let before_ticks = 116_444_736_000_000_000u64 - 10_000_000;
        assert_eq!(
            filetime_to_system_time(FILETIME {
                dwLowDateTime: before_ticks as u32,
                dwHighDateTime: (before_ticks >> 32) as u32,
            }),
            Some(before)
        );
    }

    #[test]
    fn missing_file_marks_requested_values_as_absent() {
        let reader = ShellPropertyReader::new();
        let needs = ShellNeeds {
            item_date: true,
            keywords: true,
            date_taken: true,
            dimensions: true,
            rating: true,
        };
        let mut values = ShellSortValues::default();
        reader.fill(Path::new("no-existe-shell-props.jpg"), &mut values, needs);
        assert!(!values.has_missing(needs));
        assert_eq!(values.item_date, Some(None));
        assert!(values.keywords.as_ref().is_some_and(Option::is_none));
        assert_eq!(values.date_taken, Some(None));
        assert!(values.dimensions.as_ref().is_some_and(Option::is_none));
        assert_eq!(values.rating, Some(None));
    }
}
