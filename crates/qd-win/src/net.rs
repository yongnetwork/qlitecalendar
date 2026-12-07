//! 联网子进程：`qingdian.exe --fetch <年份>`，拉取这一年、下一年的放假安排和版本信息，
//! 校验后写进缓存就退出。主进程只读缓存文件。

use std::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use qd_api::json::Json;
use qd_api::{holidays_path, parse_holidays, parse_weather, weather_path, VERSION_PATH};

use crate::helper::system_fn;
use crate::store;
use crate::util::wide;

pub const ARG: &str = "--fetch";
/// 取天气：`--weather auto` 或 `--weather 3206,11878`（纬度、经度各乘 100）。
/// auto 先问 Windows 的定位（精确到区县），拿不到再让后端按网络 IP 定位（只到城市）
pub const WEATHER_ARG: &str = "--weather";

/// 正常响应只有几 KB
const MAX_BODY: usize = 256 * 1024;
const TIMEOUT_MS: i32 = 10_000;
/// 整个请求的时限，防止对方一个字节一个字节地拖
const DEADLINE: Duration = Duration::from_secs(25);

struct Reply {
    status: u32,
    etag: String,
    body: Vec<u8>,
}

/// 退出码：0 成功，1 网络或内容有问题，2 参数不对
pub fn run(args: &[String]) -> i32 {
    let year = match args {
        [_, year] => year.parse().ok().filter(|y| (2001..=2098).contains(y)),
        _ => None,
    };
    let (Some(year), Some(base), Some(dir)) = (year, store::api_base(), store::dir()) else {
        return 2;
    };
    let dir = dir.join("cache");
    if std::fs::create_dir_all(&dir).is_err() {
        return 1;
    }
    let mut ok = true;
    for y in [year, year + 1] {
        let valid = |t: &str| match Json::parse(t).as_ref().and_then(|j| j.get("days")) {
            // 还没公布：合法，但不存
            Some(Json::Array(a)) if a.is_empty() => Some(false),
            _ => parse_holidays(t, y).map(|_| true),
        };
        ok &= refresh(&base, &holidays_path(y), &dir.join(format!("holidays-{y}.json")), valid);
    }
    let valid = |t: &str| Json::parse(t).filter(|j| j.get("latest").is_some()).map(|_| true);
    ok &= refresh(&base, VERSION_PATH, &dir.join("version.json"), valid);
    i32::from(!ok)
}

/// 天气缓存的标识，也是子进程的参数：换了城市，旧缓存就对不上，不会误用
pub fn weather_key(location: Option<(i16, i16)>) -> String {
    location.map_or_else(|| "auto".to_string(), |(lat, lng)| format!("{lat},{lng}"))
}

fn parse_key(key: &str) -> Option<Option<(i16, i16)>> {
    if key == "auto" {
        return Some(None);
    }
    let (lat, lng) = key.split_once(',')?;
    let location: (i16, i16) = (lat.parse().ok()?, lng.parse().ok()?);
    let ok = (-9000..=9000).contains(&location.0) && (-18000..=18000).contains(&location.1);
    ok.then_some(Some(location))
}

/// 退出码同上
pub fn run_weather(args: &[String]) -> i32 {
    let location = match args {
        [_, key] => parse_key(key),
        _ => None,
    };
    let (Some(location), Some(base), Some(dir)) = (location, store::api_base(), store::dir())
    else {
        return 2;
    };
    let dir = dir.join("cache");
    let fetch = |at: Option<(i16, i16)>| {
        let reply = get(&base, &weather_path(at), None).filter(|r| r.status == 200);
        let text = reply.and_then(|r| String::from_utf8(r.body).ok());
        text.filter(|t| parse_weather(t).is_some())
    };
    let here = if location.is_none() { computer_location() } else { None };
    let text = match here {
        Some(at) => fetch(Some(at)).or_else(|| fetch(None)),
        None => fetch(location),
    };
    let Some(text) = text else { return 1 };
    let now = crate::clock::instant().0;
    let saved = std::fs::create_dir_all(&dir).is_ok()
        && store::save_weather(&dir, &weather_key(location), now, &text);
    i32::from(!saved)
}

/// 电脑的位置，换成国内地图的坐标，精确到 0.01 度（约 1 公里），不多给后端。
/// 测试实例默认不用定位，结果才确定；QINGDIAN_LOCATION=1 时才用
fn computer_location() -> Option<(i16, i16)> {
    let wanted = !store::is_test() || std::env::var("QINGDIAN_LOCATION").is_ok_and(|v| v == "1");
    match wanted.then(|| crate::location::locate(Duration::from_secs(8)))? {
        crate::location::Located::At(lat, lng) => rounded(lat, lng),
        _ => None,
    }
}

fn rounded(lat: f64, lng: f64) -> Option<(i16, i16)> {
    if !qd_core::weather::in_china(lat, lng) {
        return None;
    }
    let (lat, lng) = qd_core::weather::wgs_to_gcj(lat, lng);
    Some(((lat * 100.0).round() as i16, (lng * 100.0).round() as i16))
}

/// 拉取一个地址存成文件。valid 返回 None 是内容不对，Some(false) 是没问题但不用存。
fn refresh(base: &str, path: &str, file: &Path, valid: impl Fn(&str) -> Option<bool>) -> bool {
    let etag_file = file.with_extension("etag");
    // 正文还在才带 ETag，否则服务器只回"没变"，就永远拿不到正文了
    let cached = std::fs::read_to_string(file).is_ok_and(|t| valid(&t) == Some(true));
    let etag = std::fs::read_to_string(&etag_file).ok().filter(|e| cached && is_etag(e));
    let Some(reply) = get(base, path, etag.as_deref()) else { return false };
    if reply.status == 304 && cached {
        return true;
    }
    if reply.status != 200 {
        return false;
    }
    let Ok(text) = String::from_utf8(reply.body) else { return false };
    match valid(&text) {
        None => false,
        Some(false) => true,
        Some(true) => {
            // 先删旧 ETag 再换正文：中途断电，最多下次多下载一遍
            let _ = std::fs::remove_file(&etag_file);
            let saved = store::write_atomic(file, text.as_bytes()).is_ok();
            if saved && is_etag(&reply.etag) {
                let _ = store::write_atomic(&etag_file, reply.etag.as_bytes());
            }
            saved
        }
    }
}

/// 会被放进请求头，不允许换行之类的字符
fn is_etag(s: &str) -> bool {
    (2..=80).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic())
}

/// (是否 https, 主机, 端口)
fn split_base(base: &str) -> Option<(bool, String, u16)> {
    let (secure, rest) = match base.split_once("://")? {
        ("https", r) => (true, r),
        // 明文只允许连本机，测试用
        ("http", r) if r.starts_with("127.0.0.1:") => (false, r),
        _ => return None,
    };
    match rest.split_once(':') {
        Some((host, port)) => Some((secure, host.to_string(), port.parse().ok()?)),
        None => Some((secure, rest.to_string(), if secure { 443 } else { 80 })),
    }
}

type H = *mut c_void;
type Open = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> H;
type Connect = unsafe extern "system" fn(H, *const u16, u16, u32) -> H;
type OpenRequest = unsafe extern "system" fn(
    H,
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    *const *const u16,
    u32,
) -> H;
type SetTimeouts = unsafe extern "system" fn(H, i32, i32, i32, i32) -> i32;
type SetOption = unsafe extern "system" fn(H, u32, *const c_void, u32) -> i32;
type SendRequest =
    unsafe extern "system" fn(H, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
type ReceiveResponse = unsafe extern "system" fn(H, *mut c_void) -> i32;
type QueryHeaders =
    unsafe extern "system" fn(H, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;
type ReadData = unsafe extern "system" fn(H, *mut c_void, u32, *mut u32) -> i32;
type CloseHandle = unsafe extern "system" fn(H) -> i32;

/// 用完自动关闭的 WinHTTP 句柄
struct Handle(H, CloseHandle);

impl Handle {
    fn new(h: H, close: CloseHandle) -> Option<Handle> {
        (!h.is_null()).then_some(Handle(h, close))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: 句柄有效，只关一次。
        unsafe { (self.1)(self.0) };
    }
}

/// 用系统自带的 WinHTTP：走系统代理、用系统证书库。
fn get(base: &str, path: &str, etag: Option<&str>) -> Option<Reply> {
    const AUTOMATIC_PROXY: u32 = 4;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const OPTION_DISABLE_FEATURE: u32 = 63;
    const OPTION_REDIRECT_POLICY: u32 = 88;
    const OPTION_DECOMPRESSION: u32 = 118;
    const NO_COOKIES_NO_AUTH: u32 = 1 | 4;
    const NEVER_REDIRECT: u32 = 0;
    const GZIP_DEFLATE: u32 = 3;
    const QUERY_STATUS_NUMBER: u32 = 19 | 0x2000_0000;
    const QUERY_ETAG: u32 = 54;

    let started = Instant::now();
    let (secure, host, port) = split_base(base)?;
    // SAFETY: 函数签名与 winhttp.h 一致；字符串在调用期间有效；缓冲区长度如实传入。
    unsafe {
        macro_rules! load {
            ($name:literal, $t:ty) => {
                std::mem::transmute::<crate::helper::Function, $t>(system_fn(
                    "winhttp.dll",
                    concat!($name, "\0").as_bytes(),
                )?)
            };
        }
        let close = load!("WinHttpCloseHandle", CloseHandle);
        let set_option = load!("WinHttpSetOption", SetOption);
        let agent = wide(concat!("QingDianCalendar/", env!("CARGO_PKG_VERSION")));
        let open = load!("WinHttpOpen", Open);
        let session = Handle::new(open(agent.as_ptr(), AUTOMATIC_PROXY, null(), null(), 0), close)?;
        let t = TIMEOUT_MS;
        load!("WinHttpSetTimeouts", SetTimeouts)(session.0, t, t, t, t);
        let connect = load!("WinHttpConnect", Connect);
        let connection = Handle::new(connect(session.0, wide(&host).as_ptr(), port, 0), close)?;
        let request = Handle::new(
            load!("WinHttpOpenRequest", OpenRequest)(
                connection.0,
                wide("GET").as_ptr(),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                if secure { FLAG_SECURE } else { 0 },
            ),
            close,
        )?;
        // 不跟随跳转、不带 Cookie 和登录信息；老系统不支持解压就算了
        for (option, value) in [
            (OPTION_REDIRECT_POLICY, NEVER_REDIRECT),
            (OPTION_DISABLE_FEATURE, NO_COOKIES_NO_AUTH),
            (OPTION_DECOMPRESSION, GZIP_DEFLATE),
        ] {
            set_option(request.0, option, (&raw const value).cast(), 4);
        }
        let headers = wide(&etag.map(|e| format!("If-None-Match: {e}")).unwrap_or_default());
        let (ptr, len) = if etag.is_some() { (headers.as_ptr(), u32::MAX) } else { (null(), 0) };
        let send = load!("WinHttpSendRequest", SendRequest);
        let receive = load!("WinHttpReceiveResponse", ReceiveResponse);
        if send(request.0, ptr, len, null(), 0, 0, 0) == 0 || receive(request.0, null_mut()) == 0 {
            return None;
        }
        let query = load!("WinHttpQueryHeaders", QueryHeaders);
        let (mut status, mut size) = (0u32, 4u32);
        let out = (&raw mut status).cast();
        if query(request.0, QUERY_STATUS_NUMBER, null(), out, &mut size, null_mut()) == 0 {
            return None;
        }
        let mut text = [0u16; 128];
        let mut size = size_of_val(&text) as u32;
        let out = text.as_mut_ptr().cast();
        let has = query(request.0, QUERY_ETAG, null(), out, &mut size, null_mut()) != 0;
        let etag =
            if has { String::from_utf16_lossy(&text[..size as usize / 2]) } else { String::new() };

        let read = load!("WinHttpReadData", ReadData);
        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let mut n = 0;
            if read(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                return Some(Reply { status, etag, body });
            }
            body.extend_from_slice(&chunk[..n as usize]);
            if body.len() > MAX_BODY || started.elapsed() > DEADLINE {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_addresses() {
        let https = Some((true, "api.example.com".to_string(), 443));
        assert_eq!(split_base("https://api.example.com"), https);
        assert!(split_base(qd_api::BASE_URL).is_some());
        assert_eq!(split_base("http://127.0.0.1:8080"), Some((false, "127.0.0.1".into(), 8080)));
        for bad in [
            "http://api.example.com",
            "ftp://x",
            "api.example.com",
            "http://127.0.0.1",
            "http://127.0.0.1.evil.com:80",
            "https://x:99999",
            "",
        ] {
            assert_eq!(split_base(bad), None, "{bad}");
        }
    }

    #[test]
    fn weather_keys_round_trip() {
        for l in [None, Some((3206, 11878)), Some((-9000, -18000))] {
            assert_eq!(parse_key(&weather_key(l)), Some(l));
        }
        for bad in ["", "x", "1", "1,", "9001,0", "0,18001", "1,2,3", "1.5,2", "&x=1,2"] {
            assert_eq!(parse_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn located_coordinates_are_rounded_and_shifted() {
        // 南京新街口
        let (lat, lng) = rounded(32.0416, 118.7787).unwrap();
        assert!((3203..=3206).contains(&lat) && (11878..=11880).contains(&lng), "{lat} {lng}");
        assert_eq!(rounded(37.77, -122.42), None, "国外不查");
        assert_eq!(rounded(0.0, 0.0), None);
    }

    #[test]
    fn etags_cannot_inject_headers() {
        assert!(is_etag("\"abc123\"") && is_etag("W/\"abc\""));
        for bad in ["", "\"", "\"a\"\r\nX: y", "\"中\"", "a b", &"x".repeat(81)] {
            assert!(!is_etag(bad), "{bad:?}");
        }
    }
}
