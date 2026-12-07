//! 电脑的位置：Windows 定位服务（Wi-Fi、基站，有 GPS 就用 GPS）。
//! 只在取天气的子进程里用：WinRT 会加载一批 DLL，主进程不碰。
//! 主进程只读注册表，判断用户是否允许桌面程序使用位置。

use std::ffi::c_void;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use windows_sys::core::GUID;
use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};

use crate::helper::system_fn;
use crate::util::wide;

const CONSENT: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\location";

fn consent(root: HKEY, key: &str) -> Option<String> {
    let mut buffer = [0u16; 32];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: 缓冲区大小如实传入，返回的字符串以 0 结尾。
    let r = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide("Value").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let n = (size as usize / 2).saturating_sub(1).min(buffer.len());
    (r == 0).then(|| String::from_utf16_lossy(&buffer[..n]))
}

/// 系统设置里三个开关都没关：本机定位、允许应用、允许桌面应用。没有这项设置的老系统算允许
pub fn allowed() -> bool {
    let desktop = format!("{CONSENT}\\NonPackaged");
    let keys: [(HKEY, &str); 3] = [
        (HKEY_LOCAL_MACHINE, CONSENT),
        (HKEY_CURRENT_USER, CONSENT),
        (HKEY_CURRENT_USER, &desktop),
    ];
    let on = keys.iter().all(|&(root, key)| consent(root, key).as_deref() != Some("Deny"));
    on
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Located {
    /// 纬度、经度（WGS-84）
    At(f64, f64),
    /// 用户关掉了定位
    Disabled,
    /// 没有定位设备、超时或出错
    Unavailable,
}

const IID_GEOLOCATOR: GUID = GUID::from_u128(0xA9C3BF62_4524_4989_8AA9_DE019D2E551F);
const IID_ASYNC_INFO: GUID = GUID::from_u128(0x00000036_0000_0000_C000_000000000046);
const IID_GEOPOSITION: GUID = GUID::from_u128(0xC18D0454_7D41_4FF7_A957_9DFFB4EF7F5B);
const IID_GEOCOORDINATE: GUID = GUID::from_u128(0xEE21A3AA_976A_4C70_803D_083EA55BCBC4);

/// 一个 COM 接口指针，用完释放
struct Com(*mut c_void);

type Release = unsafe extern "system" fn(*mut c_void) -> u32;
type QueryInterface = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
type GetI32 = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
type GetF64 = unsafe extern "system" fn(*mut c_void, *mut f64) -> i32;
type GetPtr = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
type Call = unsafe extern "system" fn(*mut c_void) -> i32;
type GetPosition = unsafe extern "system" fn(*mut c_void, i64, i64, *mut *mut c_void) -> i32;

impl Com {
    fn new(p: *mut c_void) -> Option<Com> {
        (!p.is_null()).then_some(Com(p))
    }

    /// 虚表里第 i 个函数
    ///
    /// # Safety
    /// i 在虚表范围内，F 是它的真实签名。
    unsafe fn method<F: Copy>(&self, i: usize) -> F {
        let table = *(self.0 as *const *const *const c_void);
        std::mem::transmute_copy(&*table.add(i))
    }

    fn query(&self, iid: &GUID) -> Option<Com> {
        let mut out = null_mut();
        // SAFETY: QueryInterface 是虚表第 0 项。
        let hr = unsafe { self.method::<QueryInterface>(0)(self.0, iid, &mut out) };
        (hr >= 0).then(|| Com::new(out)).flatten()
    }

    fn get_ptr(&self, i: usize) -> Option<Com> {
        let mut out = null_mut();
        // SAFETY: 调用者给出的是取接口指针的属性。
        let hr = unsafe { self.method::<GetPtr>(i)(self.0, &mut out) };
        (hr >= 0).then(|| Com::new(out)).flatten()
    }

    fn get_f64(&self, i: usize) -> Option<f64> {
        let mut out = f64::NAN;
        // SAFETY: 调用者给出的是取 double 的属性。
        let hr = unsafe { self.method::<GetF64>(i)(self.0, &mut out) };
        (hr >= 0 && out.is_finite()).then_some(out)
    }

    fn get_i32(&self, i: usize) -> Option<i32> {
        let mut out = -1;
        // SAFETY: 调用者给出的是取 int32 / 枚举的属性。
        let hr = unsafe { self.method::<GetI32>(i)(self.0, &mut out) };
        (hr >= 0).then_some(out)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: Release 是虚表第 2 项，每个指针只释放一次。
        unsafe { self.method::<Release>(2)(self.0) };
    }
}

// IInspectable 占虚表前 6 项
const GEOLOCATOR_STATUS: usize = 12;
const GEOLOCATOR_GET_POSITION: usize = 14;
const ASYNC_STATUS: usize = 7;
const ASYNC_ERROR_CODE: usize = 8;
const ASYNC_CANCEL: usize = 9;
const ASYNC_GET_RESULTS: usize = 8;
const POSITION_COORDINATE: usize = 6;
const COORDINATE_LATITUDE: usize = 6;
const COORDINATE_LONGITUDE: usize = 7;
const COORDINATE_ACCURACY: usize = 9;

const E_ACCESSDENIED: i32 = 0x8007_0005_u32 as i32;
/// PositionStatus::Disabled
const DISABLED: i32 = 3;
/// 超过这个误差（米）就不如按 IP 定位到城市
const WORST_ACCURACY: f64 = 20_000.0;

/// 问一次 Windows 当前位置，最多等 timeout。十分钟内的旧位置也可以用。
pub fn locate(timeout: Duration) -> Located {
    type RoInitialize = unsafe extern "system" fn(i32) -> i32;
    type CreateString = unsafe extern "system" fn(*const u16, u32, *mut *mut c_void) -> i32;
    type Activate = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
    const MULTITHREADED: i32 = 1;
    const TICKS_PER_SECOND: i64 = 10_000_000;

    // SAFETY: 函数签名与 roapi.h、winstring.h 一致；HSTRING 用完不释放，进程马上就退出。
    let geolocator = unsafe {
        let load = |name: &[u8]| system_fn("combase.dll", name);
        let (Some(init), Some(create), Some(activate)) = (
            load(b"RoInitialize\0"),
            load(b"WindowsCreateString\0"),
            load(b"RoActivateInstance\0"),
        ) else {
            return Located::Unavailable;
        };
        let init: RoInitialize = std::mem::transmute(init);
        let create: CreateString = std::mem::transmute(create);
        let activate: Activate = std::mem::transmute(activate);
        init(MULTITHREADED);
        let class: Vec<u16> = "Windows.Devices.Geolocation.Geolocator".encode_utf16().collect();
        let mut name = null_mut();
        if create(class.as_ptr(), class.len() as u32, &mut name) < 0 {
            return Located::Unavailable;
        }
        let mut object = null_mut();
        if activate(name, &mut object) < 0 {
            return Located::Unavailable;
        }
        let Some(object) = Com::new(object) else { return Located::Unavailable };
        object.query(&IID_GEOLOCATOR)
    };
    let Some(geolocator) = geolocator else { return Located::Unavailable };
    if geolocator.get_i32(GEOLOCATOR_STATUS) == Some(DISABLED) {
        return Located::Disabled;
    }
    let age = 10 * 60 * TICKS_PER_SECOND;
    let wait = timeout.as_secs() as i64 * TICKS_PER_SECOND;
    let mut operation = null_mut();
    // SAFETY: GetGeopositionAsyncWithAgeAndTimeout(TimeSpan, TimeSpan, out IAsyncOperation)
    let hr = unsafe {
        geolocator.method::<GetPosition>(GEOLOCATOR_GET_POSITION)(
            geolocator.0,
            age,
            wait,
            &mut operation,
        )
    };
    let Some(operation) = Com::new(operation).filter(|_| hr >= 0) else {
        return Located::Unavailable;
    };
    let Some(info) = operation.query(&IID_ASYNC_INFO) else { return Located::Unavailable };
    // 子进程里没有消息循环，轮询状态即可
    let started = Instant::now();
    let status = loop {
        match info.get_i32(ASYNC_STATUS) {
            Some(0) if started.elapsed() < timeout + Duration::from_secs(1) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Some(s) => break s,
            None => break -1,
        }
    };
    const COMPLETED: i32 = 1;
    if status != COMPLETED {
        // SAFETY: IAsyncInfo::Cancel
        unsafe { info.method::<Call>(ASYNC_CANCEL)(info.0) };
        // 拒绝访问也是在这一步才知道
        let denied = info.get_i32(ASYNC_ERROR_CODE) == Some(E_ACCESSDENIED);
        return if denied || geolocator.get_i32(GEOLOCATOR_STATUS) == Some(DISABLED) {
            Located::Disabled
        } else {
            Located::Unavailable
        };
    }
    let position = operation.get_ptr(ASYNC_GET_RESULTS).and_then(|p| p.query(&IID_GEOPOSITION));
    let coordinate = position
        .and_then(|p| p.get_ptr(POSITION_COORDINATE))
        .and_then(|c| c.query(&IID_GEOCOORDINATE));
    let Some(c) = coordinate else { return Located::Unavailable };
    let lat = c.get_f64(COORDINATE_LATITUDE);
    let lng = c.get_f64(COORDINATE_LONGITUDE);
    let accuracy = c.get_f64(COORDINATE_ACCURACY).unwrap_or(f64::MAX);
    match (lat, lng) {
        (Some(lat), Some(lng))
            if lat.abs() <= 90.0 && lng.abs() <= 180.0 && accuracy <= WORST_ACCURACY =>
        {
            Located::At(lat, lng)
        }
        _ => Located::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 不管这台电脑开没开定位，都要很快给出结果、不崩溃；结果和系统设置对得上
    #[test]
    fn locate_answers_within_the_timeout() {
        let started = Instant::now();
        let got = locate(Duration::from_secs(3));
        assert!(started.elapsed() < Duration::from_secs(5), "{got:?}");
        if !allowed() {
            assert_eq!(got, Located::Disabled);
        }
        println!("allowed={} located={got:?} in {:?}", allowed(), started.elapsed());
    }
}
