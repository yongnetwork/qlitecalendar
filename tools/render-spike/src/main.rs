//! M1 技术验证：对比几种渲染方式的内存和速度。
//! 用法：render_spike <none|gdi|d2d-sw|d2d-hw|d2d-dc> [停留毫秒]
//! 每次只测一种，新进程跑，互不影响。窗口会在屏幕左上角短暂出现。

#[cfg(windows)]
fn main() {
    spike::run();
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod spike {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::time::Instant;

    use qd_core::Date;
    use qd_ui::layout::{Layout, Mode, WIDTH};
    use qd_ui::theme::LIGHT;
    use qd_ui::{paint, Align, Clock, Cmd, DisplayList, Prefs, Rect, View};
    use qd_win::render_gdi::{self, Dib, FONT};
    use windows::core::{w, Interface, Result, HRESULT, HSTRING};
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::DirectWrite::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::HDC;
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32EnumProcessModules, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn memory() -> String {
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS_EX = zeroed();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(),
                size,
            );
            let mut mods = [null_mut(); 512];
            let mut needed = 0;
            K32EnumProcessModules(
                GetCurrentProcess(),
                mods.as_mut_ptr(),
                size_of_val(&mods) as u32,
                &mut needed,
            );
            let mb = |b: usize| b as f64 / 1048576.0;
            format!(
                "private={:.2}MB ws={:.2}MB dlls={}",
                mb(c.PrivateUsage),
                mb(c.WorkingSetSize),
                needed as usize / size_of::<usize>()
            )
        }
    }

    fn pump() {
        unsafe {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    /// 运行时再加载 DLL，常驻时不占内存
    unsafe fn load_fn(dll: &str, name: &[u8]) -> unsafe extern "system" fn() -> isize {
        let dll: Vec<u16> = dll.encode_utf16().chain(Some(0)).collect();
        let m = LoadLibraryExW(dll.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        GetProcAddress(m, name.as_ptr()).expect("function not found")
    }

    struct D2d {
        factory: ID2D1Factory,
        dwrite: IDWriteFactory,
    }

    impl D2d {
        unsafe fn load() -> Result<D2d> {
            type D2dFn = unsafe extern "system" fn(
                i32,
                *const windows::core::GUID,
                *const std::ffi::c_void,
                *mut *mut std::ffi::c_void,
            ) -> HRESULT;
            type DwFn = unsafe extern "system" fn(
                i32,
                *const windows::core::GUID,
                *mut *mut std::ffi::c_void,
            ) -> HRESULT;
            let d2d: D2dFn = std::mem::transmute(load_fn("d2d1.dll", b"D2D1CreateFactory\0"));
            let dw: DwFn = std::mem::transmute(load_fn("dwrite.dll", b"DWriteCreateFactory\0"));
            let mut p = null_mut();
            d2d(0, &ID2D1Factory::IID, null(), &mut p).ok()?;
            let factory = ID2D1Factory::from_raw(p);
            // 1 = 独立工厂：不连共享的字体缓存服务，释放后内存能还回去
            dw(0, &IDWriteFactory::IID, &mut p).ok()?;
            let dwrite = IDWriteFactory::from_raw(p);
            Ok(D2d { factory, dwrite })
        }

        fn props(kind: D2D1_RENDER_TARGET_TYPE) -> D2D1_RENDER_TARGET_PROPERTIES {
            D2D1_RENDER_TARGET_PROPERTIES {
                r#type: kind,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            }
        }

        unsafe fn draw(&self, rt: &ID2D1RenderTarget, list: &DisplayList) -> Result<()> {
            let color = |c: qd_ui::Color| {
                let [r, g, b] = c.rgb();
                D2D1_COLOR_F { r, g, b, a: 1.0 }
            };
            let rect = |r: &qd_ui::Rect| D2D_RECT_F {
                left: r.x,
                top: r.y,
                right: r.x + r.w,
                bottom: r.y + r.h,
            };
            let brush = rt.CreateSolidColorBrush(&color(list.background), None)?;
            let mut formats: Vec<(f32, bool, Align, IDWriteTextFormat)> = Vec::new();
            rt.BeginDraw();
            rt.Clear(Some(&color(list.background)));
            for cmd in &list.cmds {
                match cmd {
                    Cmd::Fill { rect: r, radius, color: c } => {
                        brush.SetColor(&color(*c));
                        let rr =
                            D2D1_ROUNDED_RECT { rect: rect(r), radiusX: *radius, radiusY: *radius };
                        rt.FillRoundedRectangle(&rr, &brush);
                    }
                    Cmd::Stroke { rect: r, radius, width, color: c } => {
                        brush.SetColor(&color(*c));
                        let r = r.inset(width / 2.0);
                        let rr = D2D1_ROUNDED_RECT { rect: rect(&r), radiusX: *radius, radiusY: *radius };
                        rt.DrawRoundedRectangle(&rr, &brush, *width, None);
                    }
                    Cmd::Line { from, to, width, color: c } => {
                        brush.SetColor(&color(*c));
                        let p = |p: &qd_ui::Point| windows_numerics::Vector2 { X: p.x, Y: p.y };
                        rt.DrawLine(p(from), p(to), &brush, *width, None);
                    }
                    Cmd::Text { rect: r, text, size, bold, color: c, align } => {
                        let key = (*size, *bold, *align);
                        let i = match formats.iter().position(|f| (f.0, f.1, f.2) == key) {
                            Some(i) => i,
                            None => {
                                let weight = if *bold {
                                    DWRITE_FONT_WEIGHT_BOLD
                                } else {
                                    DWRITE_FONT_WEIGHT_NORMAL
                                };
                                let f = self.dwrite.CreateTextFormat(
                                    &HSTRING::from(FONT),
                                    None,
                                    weight,
                                    DWRITE_FONT_STYLE_NORMAL,
                                    DWRITE_FONT_STRETCH_NORMAL,
                                    *size,
                                    w!("zh-CN"),
                                )?;
                                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                                f.SetTextAlignment(match align {
                                    Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                                    Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                                    Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                                })?;
                                formats.push((*size, *bold, *align, f));
                                formats.len() - 1
                            }
                        };
                        brush.SetColor(&color(*c));
                        let s: Vec<u16> = text.encode_utf16().collect();
                        rt.DrawText(
                            &s,
                            &formats[i].3,
                            &rect(r),
                            &brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }
            rt.EndDraw(None, None)
        }
    }

    type Painter = Box<dyn FnMut(&DisplayList)>;

    unsafe fn painter(mode: &str, hwnd: *mut std::ffi::c_void) -> Painter {
        let (w, h) = (WIDTH as i32, Layout::new(Mode::Roomy, true).size.1 as i32);
        match mode {
            "none" => Box::new(|_| {}),
            "gdi" => {
                let mut dib = Dib::new(w, h).unwrap();
                Box::new(move |list| {
                    let full = Rect::new(0.0, 0.0, list.size.0, list.size.1);
                    render_gdi::draw(&mut dib, list, 1.0, full);
                    let dc = GetDC(hwnd);
                    dib.blit_to(dc);
                    ReleaseDC(hwnd, dc);
                })
            }
            "d2d-sw" | "d2d-hw" => {
                let d2d = D2d::load().unwrap();
                let kind = if mode == "d2d-sw" {
                    D2D1_RENDER_TARGET_TYPE_SOFTWARE
                } else {
                    D2D1_RENDER_TARGET_TYPE_HARDWARE
                };
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: HWND(hwnd),
                    pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 },
                    presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
                };
                let rt = d2d.factory.CreateHwndRenderTarget(&D2d::props(kind), &hp).unwrap();
                Box::new(move |list| d2d.draw(&rt, list).unwrap())
            }
            "d2d-dc" => {
                let d2d = D2d::load().unwrap();
                let dib = Dib::new(w, h).unwrap();
                let rt = d2d
                    .factory
                    .CreateDCRenderTarget(&D2d::props(D2D1_RENDER_TARGET_TYPE_SOFTWARE))
                    .unwrap();
                Box::new(move |list| {
                    let rc = RECT { left: 0, top: 0, right: w, bottom: h };
                    rt.BindDC(HDC(dib.dc), &rc).unwrap();
                    d2d.draw(&rt, list).unwrap();
                    let dc = GetDC(hwnd);
                    dib.blit_to(dc);
                    ReleaseDC(hwnd, dc);
                })
            }
            _ => panic!("unknown mode {mode}"),
        }
    }

    pub fn run() {
        let mode = std::env::args().nth(1).expect("mode");
        let hold: u64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(0);
        unsafe {
            let class: Vec<u16> = "QdSpike\0".encode_utf16().collect();
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = GetModuleHandleW(null());
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                20,
                20,
                WIDTH as i32,
                Layout::new(Mode::Roomy, true).size.1 as i32,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            );
            pump();
            println!("{mode:7} base    {}", memory());

            let holidays = qd_core::calendar::Holidays::default();
            const CLOCK: Clock = Clock { hour: 15, minute: 42, second: 8 };
            let start = Date::new(2026, 1, 1);
            let lists: Vec<DisplayList> = (0..60)
                .map(|i| View::new(start.add_days(i * 6), CLOCK, Mode::Roomy, Prefs::default()))
                .map(|v| paint(&v, &holidays, &LIGHT, true))
                .collect();

            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let t = Instant::now();
            let mut paint = painter(&mode, hwnd);
            let init = t.elapsed();
            paint(&lists[0]);
            let first = t.elapsed();
            DwmFlush();
            pump();
            println!("{mode:7} frame1  {}", memory());

            let mut times: Vec<f64> = lists
                .iter()
                .cycle()
                .take(300)
                .map(|l| {
                    let t = Instant::now();
                    paint(l);
                    t.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            pump();
            println!("{mode:7} frame300 {}", memory());
            println!(
                "{mode:7} init={:.1}ms first={:.1}ms median={:.2}ms p99={:.2}ms",
                init.as_secs_f64() * 1000.0,
                first.as_secs_f64() * 1000.0,
                times[150],
                times[297]
            );
            paint(&lists[55]);
            std::thread::sleep(std::time::Duration::from_millis(hold));

            drop(paint);
            ShowWindow(hwnd, SW_HIDE);
            pump();
            std::thread::sleep(std::time::Duration::from_millis(500));
            println!("{mode:7} released {}", memory());
        }
    }
}
