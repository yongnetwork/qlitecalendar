//! 播放报时的子进程：`qingdian.exe --chime <声音> <时> <分> <音量>`，放完就退出。
//! 音频和语音组件会常驻几十个 DLL，放在子进程里，主进程不受影响。

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use qd_core::chime::{speech, synth, Sound};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    RRF_RT_REG_SZ,
};

use crate::helper::system_fn;
use crate::util::wide;

/// 命令行参数，主程序和子进程共用
pub const ARG: &str = "--chime";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub sound: Sound,
    pub hour: u32,
    pub minute: u32,
    pub volume: u32,
}

impl Request {
    pub fn to_args(self) -> String {
        let Request { sound, hour, minute, volume } = self;
        format!("{ARG} {} {hour} {minute} {volume}", sound.id())
    }

    /// args 不含程序名。不合法返回 None
    pub fn from_args(args: &[String]) -> Option<Request> {
        let [flag, sound, hour, minute, volume] = args else { return None };
        let number = |s: &String, max: u32| s.parse().ok().filter(|n| *n <= max);
        (flag == ARG).then_some(())?;
        Some(Request {
            sound: Sound::from_id(sound)?,
            hour: number(hour, 23)?,
            minute: number(minute, 59)?,
            volume: number(volume, 100)?,
        })
    }
}

/// 播放到结束，返回进程退出码
pub fn run(request: Request) -> i32 {
    let half = request.minute >= 30;
    let say = || {
        let phrase = speech::phrase(request.hour, request.minute);
        has_chinese_voice() && speak(&phrase, request.volume)
    };
    let tone = match request.sound {
        Sound::Voice => {
            if say() {
                return 0;
            }
            // 没有中文语音，或语音组件出错：改用钟声，总比不响好
            synth::bell_chime(half)
        }
        Sound::BellVoice => {
            let bell = synth::bell_chime(half);
            let wav = synth::wav(&bell, request.volume);
            let start = Instant::now();
            let rang = play_wav_async(&wav);
            let wait = |secs: f32| {
                let at = Duration::from_secs_f32(secs);
                std::thread::sleep(at.saturating_sub(start.elapsed()));
            };
            wait(synth::voice_after_bell(half));
            // 念不出来也已经响过了
            let said = say();
            // 系统是边放边读 wav 的：放完之前它必须还在，进程也不能退
            if rang {
                wait(bell.len() as f32 / synth::RATE as f32);
            }
            return i32::from(!(said || rang));
        }
        Sound::Bell => synth::bell_chime(half),
        Sound::Cuckoo => synth::cuckoo_chime(synth::cuckoo_calls(request.hour, half)),
    };
    i32::from(!play_wav(&synth::wav(&tone, request.volume)))
}

const SND_ASYNC: u32 = 0x0001;

fn play_wav(wav: &[u8]) -> bool {
    // SAFETY: 同步播放，返回时已放完。
    unsafe { play_sound(wav, 0) }
}

/// 放出去马上返回。调用者要让 wav 活到放完为止
fn play_wav_async(wav: &[u8]) -> bool {
    // SAFETY: 唯一的调用者等到整段时长过去才释放 wav。
    unsafe { play_sound(wav, SND_ASYNC) }
}

/// # Safety
/// flags 含 SND_ASYNC 时，wav 必须在放完之前一直有效。
unsafe fn play_sound(wav: &[u8], flags: u32) -> bool {
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    type PlaySound = unsafe extern "system" fn(*const c_void, *mut c_void, u32) -> i32;
    let Some(f) = system_fn("winmm.dll", b"PlaySoundW\0") else { return false };
    let play: PlaySound = std::mem::transmute(f);
    play(wav.as_ptr().cast(), null_mut(), SND_MEMORY | SND_NODEFAULT | flags) != 0
}

/// 有没有安装简体中文语音（语言编号 804，个别条目写成 "804;4"）
pub fn has_chinese_voice() -> bool {
    const TOKENS: &str = "SOFTWARE\\Microsoft\\Speech\\Voices\\Tokens";
    // SAFETY: 缓冲区长度都如实传入；句柄在返回前关闭。
    unsafe {
        let mut key: HKEY = null_mut();
        let path = wide(TOKENS);
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return false;
        }
        let mut found = false;
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let name_ptr = name.as_mut_ptr();
            let (class, class_len, time) = (null_mut(), null_mut(), null_mut());
            if RegEnumKeyExW(key, i, name_ptr, &mut len, null(), class, class_len, time) != 0 {
                break;
            }
            let sub = format!("{}\\Attributes", String::from_utf16_lossy(&name[..len as usize]));
            let mut value = [0u16; 64];
            let mut size = size_of_val(&value) as u32;
            let err = RegGetValueW(
                key,
                wide(&sub).as_ptr(),
                wide("Language").as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                value.as_mut_ptr().cast(),
                &mut size,
            );
            let chars = (size as usize / 2).saturating_sub(1).min(value.len());
            let language = String::from_utf16_lossy(&value[..chars]);
            if err == 0 && language.split(';').any(|l| l == "804") {
                found = true;
                break;
            }
        }
        RegCloseKey(key);
        found
    }
}

/// 用 SAPI 朗读。windows-sys 没有 COM 接口，这里按头文件 sapi.h 的虚表顺序手动调用。
fn speak(text: &str, volume: u32) -> bool {
    const CLSID_SP_VOICE: GUID = GUID::from_u128(0x96749377_3391_11d2_9ee3_00c04f797396);
    const IID_ISP_VOICE: GUID = GUID::from_u128(0x6c44df74_72b9_4992_a1ec_ef996e0422d4);
    const CLSCTX_INPROC_SERVER: u32 = 1;
    const COINIT_APARTMENTTHREADED: u32 = 2;
    const SPF_IS_XML: u32 = 8;
    // IUnknown 0–2，ISpNotifySource 3–9，ISpEventSource 10–12，其后是 ISpVoice 自己的
    const RELEASE: usize = 2;
    const SPEAK: usize = 20;
    const SET_VOLUME: usize = 30;

    type CoInitializeEx = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
    type CoCreateInstance = unsafe extern "system" fn(
        *const GUID,
        *mut c_void,
        u32,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT;
    type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
    type SpeakFn = unsafe extern "system" fn(*mut c_void, *const u16, u32, *mut u32) -> HRESULT;
    type SetVolumeFn = unsafe extern "system" fn(*mut c_void, u16) -> HRESULT;

    // 指定语言，系统默认语音是英文时也会换成中文的
    let xml = wide(&format!("<lang langid=\"804\">{text}</lang>"));
    // 与合成音效同一条响度曲线；SAPI 的 0 是完全静音，至少给 1
    let volume = ((synth::gain(volume) * 100.0).round() as u16).max(1);
    // SAFETY: 接口编号、虚表序号与 sapi.h 一致；voice 由 CoCreateInstance 返回，用完释放。
    unsafe {
        let (Some(init), Some(create)) = (
            system_fn("ole32.dll", b"CoInitializeEx\0"),
            system_fn("ole32.dll", b"CoCreateInstance\0"),
        ) else {
            return false;
        };
        let init: CoInitializeEx = std::mem::transmute(init);
        let create: CoCreateInstance = std::mem::transmute(create);
        if init(null_mut(), COINIT_APARTMENTTHREADED) < 0 {
            return false;
        }
        let mut voice: *mut c_void = null_mut();
        let hr =
            create(&CLSID_SP_VOICE, null_mut(), CLSCTX_INPROC_SERVER, &IID_ISP_VOICE, &mut voice);
        if hr < 0 || voice.is_null() {
            return false;
        }
        let vtable = *voice.cast::<*const *const c_void>();
        let set_volume: SetVolumeFn = std::mem::transmute(*vtable.add(SET_VOLUME));
        let speak: SpeakFn = std::mem::transmute(*vtable.add(SPEAK));
        let release: ReleaseFn = std::mem::transmute(*vtable.add(RELEASE));
        set_volume(voice, volume);
        let hr = speak(voice, xml.as_ptr(), SPF_IS_XML, null_mut());
        release(voice);
        hr >= 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split(' ').map(String::from).collect()
    }

    #[test]
    fn args_round_trip() {
        for sound in Sound::ALL {
            let r = Request { sound, hour: 23, minute: 30, volume: 100 };
            assert_eq!(Request::from_args(&args(&r.to_args())), Some(r));
        }
    }

    #[test]
    fn bad_args_are_rejected() {
        for s in [
            "",
            "--chime",
            "--chime bell 1 0",
            "--chime bell 24 0 50",
            "--chime bell 1 60 50",
            "--chime bell 1 0 101",
            "--chime bell -1 0 50",
            "--chime drum 1 0 50",
            "--other bell 1 0 50",
            "--chime bell 1 0 50 x",
        ] {
            assert_eq!(Request::from_args(&args(s)), None, "{s}");
        }
    }
}
