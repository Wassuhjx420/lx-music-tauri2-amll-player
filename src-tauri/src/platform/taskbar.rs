//! Windows 任务栏缩略图工具栏按钮（上一首 / 播放暂停 / 下一首 / 喜欢）。
//!
//! 图标矢量绘制与状态逻辑与 YesPlayMusic `taskbar_controls.cpp` 保持一致，
//! 所有 COM / D2D / GDI 操作都严格放在窗口 UI 线程（子类化窗口过程）中执行。

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaskbarState {
    pub active: bool,
    pub playing: bool,
    pub liked: bool,
}

#[cfg(target_os = "windows")]
mod imp {
    use std::array;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::Arc;

    use parking_lot::Mutex;
    use serde_json::json;
    use tauri::{AppHandle, Emitter, Manager};

    use windows::core::{w, BOOL, IUnknown, PCWSTR};
    use windows::Win32::Foundation::{
        ERROR_SUCCESS, HWND, LPARAM, LRESULT, RECT, WPARAM,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
        D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT, D2D_RECT_F,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1GeometrySink, ID2D1PathGeometry,
        ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_DASH_STYLE, D2D1_FEATURE_LEVEL,
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_USAGE,
        D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::Shell::{
        DefSubclassProc, GetWindowSubclass, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass,
        TaskbarList, THBN_CLICKED, THBF_DISABLED, THBF_ENABLED, THB_FLAGS, THB_ICON, THB_TOOLTIP,
        THUMBBUTTON, THUMBBUTTONFLAGS, THUMBBUTTONMASK,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, PostMessageW, RegisterWindowMessageW,
        ICONINFO, SM_CXSMICON, WM_APP, WM_COMMAND, WM_DPICHANGED, WM_NCDESTROY, WM_SETTINGCHANGE,
        WM_THEMECHANGED,
    };
    use windows_numerics::{Matrix3x2, Vector2};

    use crate::queue::BackgroundQueueController;

    use super::TaskbarState;

    const BTN_PREV: u32 = 0x4100;
    const BTN_PLAY_PAUSE: u32 = 0x4101;
    const BTN_NEXT: u32 = 0x4102;
    const BTN_LIKE: u32 = 0x4103;

    const SUBCLASS_ID: usize = 0x4C58_5442;
    const WM_SYNC_TASKBAR: u32 = WM_APP + 0x41;

    const PERSONALIZE_SUBKEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    const LIGHT_THEME_VALUE: &str = "SystemUsesLightTheme";

    #[derive(Debug, Clone, Copy)]
    enum Glyph {
        Prev,
        Play,
        Pause,
        Next,
        Heart,
        HeartFilled,
    }

    const GLYPHS: [Glyph; 6] = [
        Glyph::Prev,
        Glyph::Play,
        Glyph::Pause,
        Glyph::Next,
        Glyph::Heart,
        Glyph::HeartFilled,
    ];

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn is_light_taskbar_theme() -> bool {
        unsafe {
            let subkey = wide(PERSONALIZE_SUBKEY);
            let value = wide(LIGHT_THEME_VALUE);
            let mut data: u32 = 0;
            let mut size: u32 = std::mem::size_of::<u32>() as u32;
            let status = RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut data as *mut u32 as *mut c_void),
                Some(&mut size),
            );
            status == ERROR_SUCCESS && data != 0
        }
    }

    /// #18181B in light taskbar, #F7F7F8 in dark taskbar.
    fn ink_color(light_theme: bool) -> D2D1_COLOR_F {
        let hex: u32 = if light_theme { 0x18181B } else { 0xF7F7F8 };
        D2D1_COLOR_F {
            r: ((hex >> 16) & 0xFF) as f32 / 255.0,
            g: ((hex >> 8) & 0xFF) as f32 / 255.0,
            b: (hex & 0xFF) as f32 / 255.0,
            a: 1.0,
        }
    }

    fn heart_color() -> D2D1_COLOR_F {
        let hex: u32 = 0xFF5C7A;
        D2D1_COLOR_F {
            r: ((hex >> 16) & 0xFF) as f32 / 255.0,
            g: ((hex >> 8) & 0xFF) as f32 / 255.0,
            b: (hex & 0xFF) as f32 / 255.0,
            a: 1.0,
        }
    }

    fn add_polygon(
        factory: &ID2D1Factory,
        pts: &[(f32, f32)],
    ) -> windows::core::Result<ID2D1PathGeometry> {
        unsafe {
            let geo = factory.CreatePathGeometry()?;
            let sink: ID2D1GeometrySink = geo.Open()?;
            let first = pts[0];
            sink.BeginFigure(
                Vector2 {
                    X: first.0,
                    Y: first.1,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            for &(x, y) in &pts[1..] {
                sink.AddLine(Vector2 { X: x, Y: y });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(geo)
        }
    }

    fn create_heart_geometry(factory: &ID2D1Factory) -> windows::core::Result<ID2D1PathGeometry> {
        unsafe {
            let geo = factory.CreatePathGeometry()?;
            let sink: ID2D1GeometrySink = geo.Open()?;
            sink.BeginFigure(Vector2 { X: 12.0, Y: 20.0 }, D2D1_FIGURE_BEGIN_FILLED);
            let segs: [[(f32, f32); 3]; 6] = [
                [(12.0, 20.0), (3.0, 14.6), (3.0, 8.9)],
                [(3.0, 6.2), (5.1, 4.0), (7.7, 4.0)],
                [(9.6, 4.0), (11.2, 5.1), (12.0, 6.8)],
                [(12.8, 5.1), (14.4, 4.0), (16.3, 4.0)],
                [(18.9, 4.0), (21.0, 6.2), (21.0, 8.9)],
                [(21.0, 14.6), (12.0, 20.0), (12.0, 20.0)],
            ];
            for s in segs {
                let bez = D2D1_BEZIER_SEGMENT {
                    point1: Vector2 {
                        X: s[0].0,
                        Y: s[0].1,
                    },
                    point2: Vector2 {
                        X: s[1].0,
                        Y: s[1].1,
                    },
                    point3: Vector2 {
                        X: s[2].0,
                        Y: s[2].1,
                    },
                };
                sink.AddBezier(&bez);
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(geo)
        }
    }

    unsafe fn render_glyph_icon(
        factory: &ID2D1Factory,
        rt: &ID2D1DCRenderTarget,
        stroke_style: &ID2D1StrokeStyle,
        size: i32,
        glyph: Glyph,
        light_theme: bool,
    ) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
        let mem_dc: HDC = CreateCompatibleDC(None);
        if mem_dc.0.is_null() {
            return None;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default(); 1],
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let color_bmp: HBITMAP = match CreateDIBSection(
            Some(mem_dc),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        ) {
            Ok(b) if !b.0.is_null() && !bits.is_null() => b,
            Ok(b) => {
                if !b.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(b.0));
                }
                let _ = DeleteDC(mem_dc);
                return None;
            }
            Err(_) => {
                let _ = DeleteDC(mem_dc);
                return None;
            }
        };
        std::ptr::write_bytes(bits as *mut u8, 0, (size as usize) * (size as usize) * 4);

        let old_bmp = SelectObject(mem_dc, HGDIOBJ(color_bmp.0));
        let rc = RECT {
            left: 0,
            top: 0,
            right: size,
            bottom: size,
        };
        let mut draw_ok = false;
        if rt.BindDC(mem_dc, &rc).is_ok() {
            let ink = ink_color(light_theme);
            let heart = heart_color();
            let ink_brush: Option<ID2D1SolidColorBrush> =
                rt.CreateSolidColorBrush(&ink, None).ok();
            let heart_brush: Option<ID2D1SolidColorBrush> =
                rt.CreateSolidColorBrush(&heart, None).ok();

            let _ = rt.BeginDraw();
            let zero = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            };
            let _ = rt.Clear(Some(&zero));
            let scale = size as f32 / 24.0;
            let matrix = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: 0.0,
                M32: 0.0,
            };
            let _ = rt.SetTransform(&matrix);

            if let (Some(ink_brush), Some(heart_brush)) = (ink_brush.as_ref(), heart_brush.as_ref())
            {
                match glyph {
                    Glyph::Prev => {
                        if let (Ok(g1), Ok(g2)) = (
                            add_polygon(
                                factory,
                                &[(19.4, 7.4), (13.0, 12.0), (19.4, 16.6)],
                            ),
                            add_polygon(
                                factory,
                                &[(11.0, 7.4), (4.6, 12.0), (11.0, 16.6)],
                            ),
                        ) {
                            let _ = rt.FillGeometry(&g1, ink_brush, None::<&windows::Win32::Graphics::Direct2D::ID2D1Brush>);
                            let _ = rt.DrawGeometry(&g1, ink_brush, 2.6, stroke_style);
                            let _ = rt.FillGeometry(&g2, ink_brush, None::<&windows::Win32::Graphics::Direct2D::ID2D1Brush>);
                            let _ = rt.DrawGeometry(&g2, ink_brush, 2.6, stroke_style);
                        }
                    }
                    Glyph::Next => {
                        if let (Ok(g1), Ok(g2)) = (
                            add_polygon(
                                factory,
                                &[(4.6, 7.4), (11.0, 12.0), (4.6, 16.6)],
                            ),
                            add_polygon(
                                factory,
                                &[(13.0, 7.4), (19.4, 12.0), (13.0, 16.6)],
                            ),
                        ) {
                            let _ = rt.FillGeometry(&g1, ink_brush, None::<&windows::Win32::Graphics::Direct2D::ID2D1Brush>);
                            let _ = rt.DrawGeometry(&g1, ink_brush, 2.6, stroke_style);
                            let _ = rt.FillGeometry(&g2, ink_brush, None::<&windows::Win32::Graphics::Direct2D::ID2D1Brush>);
                            let _ = rt.DrawGeometry(&g2, ink_brush, 2.6, stroke_style);
                        }
                    }
                    Glyph::Play => {
                        if let Ok(g) = add_polygon(
                            factory,
                            &[(8.0, 6.6), (17.8, 12.0), (8.0, 17.4)],
                        ) {
                            let _ = rt.FillGeometry(&g, ink_brush, None::<&windows::Win32::Graphics::Direct2D::ID2D1Brush>);
                            let _ = rt.DrawGeometry(&g, ink_brush, 4.4, stroke_style);
                        }
                    }
                    Glyph::Pause => {
                        let r1 = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 6.5,
                                top: 5.0,
                                right: 10.0,
                                bottom: 19.0,
                            },
                            radiusX: 1.6,
                            radiusY: 1.6,
                        };
                        let r2 = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 14.0,
                                top: 5.0,
                                right: 17.5,
                                bottom: 19.0,
                            },
                            radiusX: 1.6,
                            radiusY: 1.6,
                        };
                        let _ = rt.FillRoundedRectangle(&r1, ink_brush);
                        let _ = rt.FillRoundedRectangle(&r2, ink_brush);
                    }
                    Glyph::Heart | Glyph::HeartFilled => {
                        if let Ok(g) = create_heart_geometry(factory) {
                            if matches!(glyph, Glyph::HeartFilled) {
                                let _ = rt.FillGeometry(&g, heart_brush, None::<&windows::Win32::Graphics::Direct2D::ID2D1Brush>);
                                let _ = rt.DrawGeometry(&g, heart_brush, 1.5, stroke_style);
                            } else {
                                let _ = rt.DrawGeometry(&g, ink_brush, 1.6, stroke_style);
                            }
                        }
                    }
                }
            }
            draw_ok = rt.EndDraw(None, None).is_ok();
        }

        SelectObject(mem_dc, old_bmp);
        let _ = DeleteDC(mem_dc);

        let mut icon = None;
        if draw_ok {
            let stride = (((size as usize) + 15) / 16) * 2;
            let mask_bits = vec![0u8; stride * (size as usize)];
            let mask_bmp = CreateBitmap(
                size,
                size,
                1,
                1,
                Some(mask_bits.as_ptr() as *const c_void),
            );
            if !mask_bmp.0.is_null() {
                let ii = ICONINFO {
                    fIcon: BOOL(1),
                    xHotspot: 0,
                    yHotspot: 0,
                    hbmMask: mask_bmp,
                    hbmColor: color_bmp,
                };
                if let Ok(h) = CreateIconIndirect(&ii) {
                    icon = Some(h);
                }
                let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
            }
        }
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        icon
    }

    fn write_tip(dst: &mut [u16; 260], text: &str) {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        const CAP: usize = 259;
        if units.len() > CAP {
            units.truncate(CAP);
            if let Some(&last) = units.last() {
                // Never split a surrogate pair.
                if (0xD800..=0xDBFF).contains(&last) {
                    units.pop();
                }
            }
        }
        dst[..units.len()].copy_from_slice(&units);
        dst[units.len()] = 0;
    }

    fn mask_flags() -> THUMBBUTTONMASK {
        THUMBBUTTONMASK(THB_ICON.0 | THB_TOOLTIP.0 | THB_FLAGS.0)
    }

    fn is_immersive_color_set(lparam: LPARAM) -> bool {
        if lparam.0 == 0 {
            return false;
        }
        unsafe {
            let p = lparam.0 as *const u16;
            let target: Vec<u16> = "ImmersiveColorSet".encode_utf16().collect();
            for (i, &ch) in target.iter().enumerate() {
                if *p.add(i) != ch {
                    return false;
                }
            }
            *p.add(target.len()) == 0
        }
    }

    struct SubclassCtx {
        controller: Arc<TaskbarController>,
        app: AppHandle,
        hwnd_val: isize,
        taskbar_created_msg: u32,
        taskbar: Option<ITaskbarList3>,
        factory: Option<ID2D1Factory>,
        rt: Option<ID2D1DCRenderTarget>,
        stroke_style: Option<ID2D1StrokeStyle>,
        icons: [Option<windows::Win32::UI::WindowsAndMessaging::HICON>; 6],
        has_icons: bool,
        buttons_added: bool,
        cached_dpi: u32,
        cached_light: bool,
    }

    impl SubclassCtx {
        fn hwnd(&self) -> HWND {
            HWND(self.hwnd_val as *mut c_void)
        }

        fn destroy_icons(&mut self) {
            for icon in self.icons.iter_mut() {
                if let Some(icon) = icon.take() {
                    unsafe {
                        let _ = DestroyIcon(icon);
                    }
                }
            }
            self.has_icons = false;
        }

        fn init_taskbar_and_sync(&mut self) {
            self.taskbar = None;
            self.buttons_added = false;
            unsafe {
                if let Ok(taskbar) = CoCreateInstance::<_, ITaskbarList3>(
                    &TaskbarList,
                    None::<&IUnknown>,
                    CLSCTX_INPROC_SERVER,
                ) {
                    if taskbar.HrInit().is_ok() {
                        self.taskbar = Some(taskbar);
                        self.sync_buttons();
                    }
                }
            }
        }

        fn on_theme_or_dpi_changed(&mut self, dpi: u32) {
            let mut dpi = dpi;
            if dpi == 0 {
                dpi = unsafe { GetDpiForWindow(self.hwnd()) };
            }
            if dpi == 0 {
                dpi = 96;
            }
            if self.rebuild_icons_if_needed(dpi) {
                self.sync_buttons();
            }
        }

        fn rebuild_icons_if_needed(&mut self, dpi_override: u32) -> bool {
            let dpi = if dpi_override != 0 {
                dpi_override
            } else {
                let d = unsafe { GetDpiForWindow(self.hwnd()) };
                if d != 0 {
                    d
                } else {
                    96
                }
            };
            let light = is_light_taskbar_theme();
            if self.has_icons && dpi == self.cached_dpi && light == self.cached_light {
                return false;
            }

            if self.factory.is_none() {
                self.factory = unsafe {
                    D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                }
                .ok();
            }
            let Some(factory) = self.factory.clone() else {
                return false;
            };

            if self.rt.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: Default::default(),
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE(0),
                    minLevel: D2D1_FEATURE_LEVEL(0),
                };
                self.rt = unsafe { factory.CreateDCRenderTarget(&props) }.ok();
            }
            let Some(rt) = self.rt.clone() else {
                return false;
            };

            if self.stroke_style.is_none() {
                use windows::Win32::Graphics::Direct2D::{
                    D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND,
                };
                let props = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE(0),
                    dashOffset: 0.0,
                };
                self.stroke_style = unsafe { factory.CreateStrokeStyle(&props, None) }.ok();
            }
            let Some(stroke_style) = self.stroke_style.clone() else {
                return false;
            };

            let icon_px =
                unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.max(16);

            let mut next_icons: [Option<windows::Win32::UI::WindowsAndMessaging::HICON>; 6] =
                array::from_fn(|_| None);
            for (i, glyph) in GLYPHS.iter().enumerate() {
                next_icons[i] = unsafe {
                    render_glyph_icon(&factory, &rt, &stroke_style, icon_px, *glyph, light)
                };
                if next_icons[i].is_none() {
                    for icon in next_icons.iter_mut() {
                        if let Some(icon) = icon.take() {
                            unsafe {
                                let _ = DestroyIcon(icon);
                            }
                        }
                    }
                    return false;
                }
            }

            self.destroy_icons();
            self.icons = next_icons;
            self.has_icons = true;
            self.cached_dpi = dpi;
            self.cached_light = light;
            true
        }

        fn sync_buttons(&mut self) {
            if self.taskbar.is_none() {
                return;
            }
            self.rebuild_icons_if_needed(0);
            if !self.has_icons {
                return;
            }
            let Some(taskbar) = self.taskbar.as_ref() else {
                return;
            };

            let state = *self.controller.state.lock();
            let flags: THUMBBUTTONFLAGS = if state.active {
                THBF_ENABLED
            } else {
                THBF_DISABLED
            };
            let mask = mask_flags();

            let mut buttons = [THUMBBUTTON::default(); 4];

            buttons[0].dwMask = mask;
            buttons[0].iId = BTN_PREV;
            buttons[0].hIcon = self.icons[0].unwrap_or(windows::Win32::UI::WindowsAndMessaging::HICON(
                std::ptr::null_mut(),
            ));
            buttons[0].dwFlags = flags;
            write_tip(&mut buttons[0].szTip, "上一首");

            buttons[1].dwMask = mask;
            buttons[1].iId = BTN_PLAY_PAUSE;
            buttons[1].hIcon = if state.playing {
                self.icons[2]
            } else {
                self.icons[1]
            }
            .unwrap_or(windows::Win32::UI::WindowsAndMessaging::HICON(
                std::ptr::null_mut(),
            ));
            buttons[1].dwFlags = flags;
            write_tip(
                &mut buttons[1].szTip,
                if state.playing { "暂停" } else { "播放" },
            );

            buttons[2].dwMask = mask;
            buttons[2].iId = BTN_NEXT;
            buttons[2].hIcon = self.icons[3].unwrap_or(windows::Win32::UI::WindowsAndMessaging::HICON(
                std::ptr::null_mut(),
            ));
            buttons[2].dwFlags = flags;
            write_tip(&mut buttons[2].szTip, "下一首");

            buttons[3].dwMask = mask;
            buttons[3].iId = BTN_LIKE;
            buttons[3].hIcon = if state.liked {
                self.icons[5]
            } else {
                self.icons[4]
            }
            .unwrap_or(windows::Win32::UI::WindowsAndMessaging::HICON(
                std::ptr::null_mut(),
            ));
            buttons[3].dwFlags = flags;
            write_tip(
                &mut buttons[3].szTip,
                if state.liked { "取消喜欢" } else { "喜欢" },
            );

            let hwnd = self.hwnd();
            unsafe {
                if !self.buttons_added {
                    if taskbar.ThumbBarAddButtons(hwnd, &buttons).is_ok() {
                        self.buttons_added = true;
                    }
                } else {
                    let _ = taskbar.ThumbBarUpdateButtons(hwnd, &buttons);
                }
            }
        }
    }

    impl Drop for SubclassCtx {
        fn drop(&mut self) {
            self.destroy_icons();
        }
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uidsubclass: usize,
        dwrefdata: usize,
    ) -> LRESULT {
        if dwrefdata == 0 {
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        let ctx = &mut *(dwrefdata as *mut SubclassCtx);

        if msg == ctx.taskbar_created_msg {
            ctx.init_taskbar_and_sync();
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        if msg == WM_SYNC_TASKBAR {
            ctx.sync_buttons();
            return LRESULT(0);
        }
        if msg == WM_DPICHANGED {
            let dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
            ctx.on_theme_or_dpi_changed(dpi);
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        if msg == WM_THEMECHANGED {
            ctx.on_theme_or_dpi_changed(0);
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        if msg == WM_SETTINGCHANGE {
            if is_immersive_color_set(lparam) {
                ctx.on_theme_or_dpi_changed(0);
            }
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        if msg == WM_COMMAND {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == THBN_CLICKED {
                let id = (wparam.0 & 0xFFFF) as u32;
                match id {
                    BTN_PREV => {
                        let queue = ctx.app.state::<Arc<BackgroundQueueController>>();
                        queue.handle_tray_action("prev");
                        return LRESULT(0);
                    }
                    BTN_PLAY_PAUSE => {
                        let playing = ctx
                            .app
                            .state::<Arc<crate::ipc_router::WindowState>>()
                            .is_playing
                            .load(Ordering::Relaxed);
                        let action = if playing { "pause" } else { "play" };
                        let queue = ctx.app.state::<Arc<BackgroundQueueController>>();
                        queue.handle_tray_action(action);
                        return LRESULT(0);
                    }
                    BTN_NEXT => {
                        let queue = ctx.app.state::<Arc<BackgroundQueueController>>();
                        queue.handle_tray_action("next");
                        return LRESULT(0);
                    }
                    BTN_LIKE => {
                        let liked = ctx.controller.is_liked();
                        let action = if liked { "unCollect" } else { "collect" };
                        if let Some(win) = ctx.app.get_webview_window("main") {
                            let _ = win.emit(
                                "winMain_player_action_on_button_click",
                                json!({ "action": action }),
                            );
                        }
                        return LRESULT(0);
                    }
                    _ => {}
                }
            }
        }
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
            let _ = ctx.controller.active_hwnd.compare_exchange(
                ctx.hwnd_val,
                0,
                Ordering::Release,
                Ordering::Relaxed,
            );
            drop(Box::from_raw(ctx as *mut SubclassCtx));
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub struct TaskbarController {
        state: Mutex<TaskbarState>,
        active_hwnd: AtomicIsize,
    }

    impl TaskbarController {
        pub fn new() -> Self {
            Self {
                state: Mutex::new(TaskbarState::default()),
                active_hwnd: AtomicIsize::new(0),
            }
        }

        pub fn attach_window(&self, app: &AppHandle, win: &tauri::WebviewWindow) {
            let Ok(hwnd) = win.hwnd() else {
                return;
            };
            let hwnd_val = hwnd.0 as isize;
            if hwnd_val == 0 {
                return;
            }
            let app_for_thread = app.clone();
            let _ = app.run_on_main_thread(move || {
                let app_cl = app_for_thread;
                let controller = Arc::clone(&app_cl.state::<Arc<TaskbarController>>().inner());
                unsafe {
                    let hwnd = HWND(hwnd_val as *mut c_void);

                    // Remove any previous subclass installed on this HWND.
                    let mut old_refdata: usize = 0;
                    if GetWindowSubclass(
                        hwnd,
                        Some(subclass_proc),
                        SUBCLASS_ID,
                        Some(&mut old_refdata),
                    )
                    .as_bool()
                        && old_refdata != 0
                    {
                        let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
                        drop(Box::from_raw(old_refdata as *mut SubclassCtx));
                    }

                    controller.active_hwnd.store(hwnd_val, Ordering::Release);

                    let created_msg = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
                    let ctx = Box::new(SubclassCtx {
                        controller,
                        app: app_cl,
                        hwnd_val,
                        taskbar_created_msg: created_msg,
                        taskbar: None,
                        factory: None,
                        rt: None,
                        stroke_style: None,
                        icons: array::from_fn(|_| None),
                        has_icons: false,
                        buttons_added: false,
                        cached_dpi: 0,
                        cached_light: false,
                    });
                    let raw = Box::into_raw(ctx);
                    if SetWindowSubclass(
                        hwnd,
                        Some(subclass_proc),
                        SUBCLASS_ID,
                        raw as usize,
                    )
                    .as_bool()
                    {
                        // TaskbarButtonCreated may already have fired before subclassing.
                        (*raw).init_taskbar_and_sync();
                    } else {
                        drop(Box::from_raw(raw));
                    }
                }
            });
        }

        pub fn update_state(
            &self,
            _app: &AppHandle,
            active: Option<bool>,
            playing: Option<bool>,
            liked: Option<bool>,
        ) {
            let changed = {
                let mut st = self.state.lock();
                let prev = *st;
                if let Some(v) = active {
                    st.active = v;
                }
                if let Some(v) = playing {
                    st.playing = v;
                }
                if let Some(v) = liked {
                    st.liked = v;
                }
                *st != prev
            };
            if !changed {
                return;
            }
            let hwnd_val = self.active_hwnd.load(Ordering::Acquire);
            if hwnd_val != 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_val as *mut c_void)),
                        WM_SYNC_TASKBAR,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }

        pub fn is_liked(&self) -> bool {
            self.state.lock().liked
        }
    }

    impl Default for TaskbarController {
        fn default() -> Self {
            Self::new()
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use parking_lot::Mutex;
    use tauri::{AppHandle, Manager};

    use super::TaskbarState;

    pub struct TaskbarController {
        state: Mutex<TaskbarState>,
    }

    impl TaskbarController {
        pub fn new() -> Self {
            Self {
                state: Mutex::new(TaskbarState::default()),
            }
        }

        pub fn attach_window(&self, _app: &AppHandle, _win: &tauri::WebviewWindow) {}

        pub fn update_state(
            &self,
            _app: &AppHandle,
            active: Option<bool>,
            playing: Option<bool>,
            liked: Option<bool>,
        ) {
            let mut st = self.state.lock();
            if let Some(v) = active {
                st.active = v;
            }
            if let Some(v) = playing {
                st.playing = v;
            }
            if let Some(v) = liked {
                st.liked = v;
            }
        }

        pub fn is_liked(&self) -> bool {
            self.state.lock().liked
        }
    }

    impl Default for TaskbarController {
        fn default() -> Self {
            Self::new()
        }
    }
}

pub use imp::TaskbarController;
