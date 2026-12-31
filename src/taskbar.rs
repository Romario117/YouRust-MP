//! Native Windows Taskbar Thumbnail Toolbar (`ITaskbarList3`) integration.
//!
//! Adds interactive playback controls (Favorite, Previous, Play/Pause, Next) directly
//! beneath the live window preview when hovering over the YouRust MP icon in the Windows
//! taskbar, keeping icon state and tooltips synchronized in real time.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarAction {
    ToggleFavorite,
    Previous,
    TogglePlay,
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaskbarPlaybackState {
    pub has_track: bool,
    pub is_playing: bool,
    pub is_favorite: bool,
    pub can_skip: bool,
}

const BTN_FAVORITE: u32 = 1001;
const BTN_PREV: u32 = 1002;
const BTN_PLAY_PAUSE: u32 = 1003;
const BTN_NEXT: u32 = 1004;

impl TaskbarAction {
    fn from_button_id(id: u32) -> Option<Self> {
        match id {
            BTN_FAVORITE => Some(Self::ToggleFavorite),
            BTN_PREV => Some(Self::Previous),
            BTN_PLAY_PAUSE => Some(Self::TogglePlay),
            BTN_NEXT => Some(Self::Next),
            _ => None,
        }
    }
}

/// Encodes a UTF-8 tooltip string into the fixed 260-element null-terminated UTF-16
/// buffer required by Win32 `THUMBBUTTON.szTip`.
fn encode_tooltip(text: &str) -> [u16; 260] {
    let mut buf = [0u16; 260];
    for (dst, code_unit) in buf.iter_mut().take(259).zip(text.encode_utf16()) {
        *dst = code_unit;
    }
    buf
}

#[cfg(windows)]
mod imp {
    use super::{
        BTN_FAVORITE, BTN_NEXT, BTN_PLAY_PAUSE, BTN_PREV, TaskbarAction, TaskbarPlaybackState,
        encode_tooltip,
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{
        HINSTANCE, HWND, LPARAM, LRESULT, RPC_E_CHANGED_MODE, S_FALSE, S_OK, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS,
        THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON,
        TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ChangeWindowMessageFilterEx, CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON,
        ICON_BIG, ICON_SMALL, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MSGFLT_ALLOW,
        RegisterWindowMessageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW,
        WM_COMMAND, WM_NCDESTROY, WM_SETICON, WM_SETTINGCHANGE,
    };
    use windows::core::{BOOL, PCWSTR, w};

    const SUBCLASS_ID: usize = 0x5952_5442; // "YRTB"

    enum SubclassEvent {
        TaskbarButtonCreated,
        SystemThemeChanged,
        Action(TaskbarAction),
    }

    struct SubclassContext {
        taskbar_created_msg: u32,
        event_tx: mpsc::Sender<SubclassEvent>,
        egui_ctx: egui::Context,
        freed: Arc<AtomicBool>,
    }

    struct OwnedIcon(HICON);

    impl OwnedIcon {
        fn raw(&self) -> HICON {
            self.0
        }
    }

    impl Drop for OwnedIcon {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(self.0);
                }
            }
        }
    }

    struct IconSet {
        light_taskbar: bool,
        fav_off: OwnedIcon,
        fav_on: OwnedIcon,
        prev: OwnedIcon,
        play: OwnedIcon,
        pause: OwnedIcon,
        next: OwnedIcon,
    }

    impl IconSet {
        fn build(light_taskbar: bool) -> Option<Self> {
            let sm_icon = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
            let size = sm_icon.max(32).min(64);
            let fg = if light_taskbar {
                [28u8, 28, 32]
            } else {
                [255u8, 255, 255]
            };
            // Signature YouRust MP crimson-rose accent for active favorite heart
            let fav_accent = [242u8, 38, 72];

            Some(Self {
                light_taskbar,
                fav_off: create_hicon_from_rgba(
                    size,
                    &render_glyph_rgba(size, GlyphKind::HeartOutline, fg),
                )?,
                fav_on: create_hicon_from_rgba(
                    size,
                    &render_glyph_rgba(size, GlyphKind::HeartFilled, fav_accent),
                )?,
                prev: create_hicon_from_rgba(size, &render_glyph_rgba(size, GlyphKind::Prev, fg))?,
                play: create_hicon_from_rgba(size, &render_glyph_rgba(size, GlyphKind::Play, fg))?,
                pause: create_hicon_from_rgba(
                    size,
                    &render_glyph_rgba(size, GlyphKind::Pause, fg),
                )?,
                next: create_hicon_from_rgba(size, &render_glyph_rgba(size, GlyphKind::Next, fg))?,
            })
        }
    }

    pub struct TaskbarControls {
        hwnd: HWND,
        taskbar: Option<ITaskbarList3>,
        icons: Option<IconSet>,
        window_icon_big: Option<OwnedIcon>,
        window_icon_small: Option<OwnedIcon>,
        buttons_added: bool,
        fallback_attempted: bool,
        created_at: Instant,
        last_state: Option<TaskbarPlaybackState>,
        event_rx: mpsc::Receiver<SubclassEvent>,
        subclass_ctx_ptr: *mut SubclassContext,
        subclass_freed: Arc<AtomicBool>,
        com_initialized_here: bool,
    }

    impl TaskbarControls {
        pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
            let hwnd = extract_hwnd(cc)?;
            let com_initialized_here = init_com_sta();

            let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
            unsafe {
                if taskbar_created_msg != 0 {
                    let _ = ChangeWindowMessageFilterEx(
                        hwnd,
                        taskbar_created_msg,
                        MSGFLT_ALLOW,
                        None,
                    );
                }
                let _ = ChangeWindowMessageFilterEx(hwnd, WM_COMMAND, MSGFLT_ALLOW, None);
            }

            let (event_tx, event_rx) = mpsc::channel();
            let subclass_freed = Arc::new(AtomicBool::new(false));
            let ctx_box = Box::new(SubclassContext {
                taskbar_created_msg,
                event_tx,
                egui_ctx: cc.egui_ctx.clone(),
                freed: Arc::clone(&subclass_freed),
            });
            let subclass_ctx_ptr = Box::into_raw(ctx_box);

            let ok = unsafe {
                SetWindowSubclass(
                    hwnd,
                    Some(taskbar_subclass_proc),
                    SUBCLASS_ID,
                    subclass_ctx_ptr as usize,
                )
            };
            if !ok.as_bool() {
                unsafe {
                    drop(Box::from_raw(subclass_ctx_ptr));
                }
                if com_initialized_here {
                    unsafe {
                        CoUninitialize();
                    }
                }
                return None;
            }

            let icons = IconSet::build(is_windows_light_taskbar());
            let (window_icon_big, window_icon_small) = load_embedded_app_icons();
            apply_window_icons(hwnd, window_icon_big.as_ref(), window_icon_small.as_ref());

            Some(Self {
                hwnd,
                taskbar: None,
                icons,
                window_icon_big,
                window_icon_small,
                buttons_added: false,
                fallback_attempted: false,
                created_at: Instant::now(),
                last_state: None,
                event_rx,
                subclass_ctx_ptr,
                subclass_freed,
                com_initialized_here,
            })
        }

        /// Drains click/shell events from the Win32 window subclass and returns user actions.
        pub fn drain_actions(&mut self, current_state: TaskbarPlaybackState) -> Vec<TaskbarAction> {
            let mut actions = Vec::new();
            let mut need_recreate_buttons = false;
            let mut need_theme_check = false;

            while let Ok(ev) = self.event_rx.try_recv() {
                match ev {
                    SubclassEvent::TaskbarButtonCreated => {
                        need_recreate_buttons = true;
                    }
                    SubclassEvent::SystemThemeChanged => {
                        need_theme_check = true;
                    }
                    SubclassEvent::Action(act) => {
                        actions.push(act);
                    }
                }
            }

            if need_theme_check {
                let light = is_windows_light_taskbar();
                let changed = self
                    .icons
                    .as_ref()
                    .is_none_or(|icons| icons.light_taskbar != light);
                if changed {
                    if let Some(new_icons) = IconSet::build(light) {
                        self.icons = Some(new_icons);
                        self.last_state = None;
                    }
                }
            }

            if need_recreate_buttons {
                // Re-apply window icons and re-acquire ITaskbarList3 in case Explorer restarted
                // or the taskbar button was pinned/unpinned while running.
                apply_window_icons(
                    self.hwnd,
                    self.window_icon_big.as_ref(),
                    self.window_icon_small.as_ref(),
                );
                self.taskbar = create_taskbar_list3();
                self.buttons_added = false;
                self.last_state = None;
                self.try_add_or_update(current_state);
            }

            actions
        }

        /// Returns `true` when the toolbar has not yet registered with Explorer and still
        /// needs a single delayed UI tick to run its fallback registration if needed.
        pub fn needs_fallback_wakeup(&self) -> bool {
            !self.buttons_added && !self.fallback_attempted
        }

        /// Keeps the taskbar thumbnail toolbar buttons synchronized with current playback state.
        pub fn sync(&mut self, state: TaskbarPlaybackState) {
            if !self.buttons_added {
                // Fallback if TaskbarButtonCreated fired before our subclass was attached.
                if !self.fallback_attempted
                    && self.created_at.elapsed() >= Duration::from_millis(350)
                {
                    self.fallback_attempted = true;
                    if self.taskbar.is_none() {
                        self.taskbar = create_taskbar_list3();
                    }
                    self.try_add_or_update(state);
                }
                return;
            }

            if self.last_state == Some(state) {
                return;
            }

            let Some(taskbar) = self.taskbar.as_ref() else {
                return;
            };
            let Some(buttons) = self.build_buttons(state) else {
                return;
            };

            let res = unsafe { taskbar.ThumbBarUpdateButtons(self.hwnd, &buttons) };
            if res.is_ok() {
                self.last_state = Some(state);
            }
        }

        fn try_add_or_update(&mut self, state: TaskbarPlaybackState) {
            if self.taskbar.is_none() {
                self.taskbar = create_taskbar_list3();
            }
            let Some(taskbar) = self.taskbar.as_ref() else {
                return;
            };
            let Some(buttons) = self.build_buttons(state) else {
                return;
            };

            let added = unsafe { taskbar.ThumbBarAddButtons(self.hwnd, &buttons) };
            if added.is_ok() {
                self.buttons_added = true;
                self.last_state = Some(state);
            } else {
                // If buttons already exist on this HWND (e.g. duplicate creation event),
                // fall back to updating them in place.
                if unsafe { taskbar.ThumbBarUpdateButtons(self.hwnd, &buttons) }.is_ok() {
                    self.buttons_added = true;
                    self.last_state = Some(state);
                }
            }
        }

        fn build_buttons(&self, state: TaskbarPlaybackState) -> Option<[THUMBBUTTON; 4]> {
            let icons = self.icons.as_ref()?;
            let mask = THB_ICON | THB_TOOLTIP | THB_FLAGS;

            let fav_flags = if state.has_track {
                THBF_ENABLED
            } else {
                THBF_DISABLED
            };
            let play_flags = if state.has_track {
                THBF_ENABLED
            } else {
                THBF_DISABLED
            };
            let skip_flags = if state.has_track || state.can_skip {
                THBF_ENABLED
            } else {
                THBF_DISABLED
            };

            let fav_btn = THUMBBUTTON {
                dwMask: mask,
                iId: BTN_FAVORITE,
                iBitmap: 0,
                hIcon: if state.is_favorite {
                    icons.fav_on.raw()
                } else {
                    icons.fav_off.raw()
                },
                szTip: encode_tooltip(if state.is_favorite {
                    "Quitar de favoritos"
                } else {
                    "Guardar en favoritos"
                }),
                dwFlags: fav_flags,
            };

            let prev_btn = THUMBBUTTON {
                dwMask: mask,
                iId: BTN_PREV,
                iBitmap: 0,
                hIcon: icons.prev.raw(),
                szTip: encode_tooltip("Canción anterior"),
                dwFlags: skip_flags,
            };

            let play_btn = THUMBBUTTON {
                dwMask: mask,
                iId: BTN_PLAY_PAUSE,
                iBitmap: 0,
                hIcon: if state.is_playing {
                    icons.pause.raw()
                } else {
                    icons.play.raw()
                },
                szTip: encode_tooltip(if state.is_playing {
                    "Pausar"
                } else {
                    "Reproducir"
                }),
                dwFlags: play_flags,
            };

            let next_btn = THUMBBUTTON {
                dwMask: mask,
                iId: BTN_NEXT,
                iBitmap: 0,
                hIcon: icons.next.raw(),
                szTip: encode_tooltip("Siguiente canción"),
                dwFlags: skip_flags,
            };

            Some([fav_btn, prev_btn, play_btn, next_btn])
        }
    }

    impl Drop for TaskbarControls {
        fn drop(&mut self) {
            // Drop COM interface before potentially uninitializing COM.
            self.taskbar = None;
            self.icons = None;
            self.window_icon_big = None;
            self.window_icon_small = None;

            unsafe {
                let removed =
                    RemoveWindowSubclass(self.hwnd, Some(taskbar_subclass_proc), SUBCLASS_ID);
                if removed.as_bool() && !self.subclass_freed.swap(true, Ordering::AcqRel) {
                    drop(Box::from_raw(self.subclass_ctx_ptr));
                }
                if self.com_initialized_here {
                    CoUninitialize();
                }
            }
        }
    }

    unsafe extern "system" fn taskbar_subclass_proc(
        hwnd: HWND,
        umsg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uidsubclass: usize,
        dwrefdata: usize,
    ) -> LRESULT {
        if dwrefdata != 0 {
            let ctx = unsafe { &*(dwrefdata as *const SubclassContext) };

            if ctx.taskbar_created_msg != 0 && umsg == ctx.taskbar_created_msg {
                let _ = ctx.event_tx.send(SubclassEvent::TaskbarButtonCreated);
                ctx.egui_ctx.request_repaint();
            } else if umsg == WM_SETTINGCHANGE {
                let _ = ctx.event_tx.send(SubclassEvent::SystemThemeChanged);
                ctx.egui_ctx.request_repaint();
            } else if umsg == WM_COMMAND {
                let hiword = ((wparam.0 >> 16) & 0xFFFF) as u32;
                let loword = (wparam.0 & 0xFFFF) as u32;
                if hiword == THBN_CLICKED {
                    if let Some(action) = TaskbarAction::from_button_id(loword) {
                        let _ = ctx.event_tx.send(SubclassEvent::Action(action));
                        ctx.egui_ctx.request_repaint();
                        return LRESULT(0);
                    }
                }
            } else if umsg == WM_NCDESTROY {
                let freed = Arc::clone(&ctx.freed);
                unsafe {
                    let _ = RemoveWindowSubclass(hwnd, Some(taskbar_subclass_proc), uidsubclass);
                    if !freed.swap(true, Ordering::AcqRel) {
                        drop(Box::from_raw(dwrefdata as *mut SubclassContext));
                    }
                }
                return unsafe { DefSubclassProc(hwnd, umsg, wparam, lparam) };
            }
        }

        unsafe { DefSubclassProc(hwnd, umsg, wparam, lparam) }
    }

    fn extract_hwnd(cc: &eframe::CreationContext<'_>) -> Option<HWND> {
        let handle = cc.window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(win32) => Some(HWND(win32.hwnd.get() as *mut c_void)),
            _ => None,
        }
    }

    fn init_com_sta() -> bool {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            true
        } else {
            // RPC_E_CHANGED_MODE means COM is already initialized on this thread;
            // do not call CoUninitialize in Drop.
            let _ = hr == RPC_E_CHANGED_MODE;
            false
        }
    }

    fn create_taskbar_list3() -> Option<ITaskbarList3> {
        unsafe {
            let taskbar: ITaskbarList3 =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            taskbar.HrInit().ok()?;
            Some(taskbar)
        }
    }

    /// Loads the multi-resolution app icon embedded in the PE binary (`RT_GROUP_ICON` ID 1)
    /// at exact system big/small metrics so titlebar, Alt+Tab, and taskbar stay crisp.
    fn load_embedded_app_icons() -> (Option<OwnedIcon>, Option<OwnedIcon>) {
        let Ok(module) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else {
            return (None, None);
        };
        let hinst = HINSTANCE(module.0);
        let res_id = PCWSTR(1 as *const u16);

        let load_sized = |cx_metric, cy_metric| -> Option<OwnedIcon> {
            let cx = unsafe { GetSystemMetrics(cx_metric) }.max(16);
            let cy = unsafe { GetSystemMetrics(cy_metric) }.max(16);
            let handle = unsafe {
                LoadImageW(Some(hinst), res_id, IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR).ok()?
            };
            let hicon = HICON(handle.0);
            (!hicon.is_invalid()).then_some(OwnedIcon(hicon))
        };

        (
            load_sized(SM_CXICON, SM_CYICON),
            load_sized(SM_CXSMICON, SM_CYSMICON),
        )
    }

    fn apply_window_icons(hwnd: HWND, big: Option<&OwnedIcon>, small: Option<&OwnedIcon>) {
        unsafe {
            if let Some(icon) = big {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(icon.raw().0 as isize)),
                );
            }
            if let Some(icon) = small {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(icon.raw().0 as isize)),
                );
            }
        }
    }

    fn is_windows_light_taskbar() -> bool {
        let mut value: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("SystemUsesLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        status.is_ok() && value != 0
    }

    /// Creates a 32-bit ARGB Win32 `HICON` from straight-alpha RGBA pixel data.
    fn create_hicon_from_rgba(size: u32, rgba: &[u8]) -> Option<OwnedIcon> {
        let expected = (size as usize) * (size as usize) * 4;
        if size == 0 || rgba.len() != expected {
            return None;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits_ptr: *mut c_void = std::ptr::null_mut();
        let hbm_color =
            unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()? };
        if bits_ptr.is_null() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            }
            return None;
        }

        // Convert RGBA -> BGRA directly into the DIB section.
        let dst = unsafe { std::slice::from_raw_parts_mut(bits_ptr as *mut u8, expected) };
        for (src_px, dst_px) in rgba.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            dst_px[0] = src_px[2]; // B
            dst_px[1] = src_px[1]; // G
            dst_px[2] = src_px[0]; // R
            dst_px[3] = src_px[3]; // A
        }

        // Monochrome 1-bpp AND mask (WORD-aligned scanlines): bit=1 marks fully transparent pixels.
        let mask_stride = ((size + 15) / 16) * 2;
        let mut mask_bits = vec![0u8; (mask_stride * size) as usize];
        for y in 0..size {
            for x in 0..size {
                let alpha = rgba[((y * size + x) * 4 + 3) as usize];
                if alpha == 0 {
                    let byte_idx = (y * mask_stride + x / 8) as usize;
                    mask_bits[byte_idx] |= 0x80 >> (x % 8);
                }
            }
        }

        let hbm_mask = unsafe {
            CreateBitmap(
                size as i32,
                size as i32,
                1,
                1,
                Some(mask_bits.as_ptr().cast()),
            )
        };
        if hbm_mask.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            }
            return None;
        }

        let icon_info = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };

        let icon_res = unsafe { CreateIconIndirect(&icon_info) };
        unsafe {
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        }

        icon_res.ok().map(OwnedIcon)
    }

    #[derive(Clone, Copy)]
    pub(super) enum GlyphKind {
        HeartOutline,
        HeartFilled,
        Prev,
        Play,
        Pause,
        Next,
    }

    /// Renders a 4x4 supersampled anti-aliased RGBA icon glyph for the taskbar toolbar.
    pub(super) fn render_glyph_rgba(size: u32, kind: GlyphKind, rgb: [u8; 3]) -> Vec<u8> {
        let mut rgba = vec![0u8; (size as usize) * (size as usize) * 4];
        let inv = 2.0 / (size as f32);
        let aa_width = inv * 0.75;

        for y in 0..size {
            for x in 0..size {
                let mut coverage = 0.0f32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = (x as f32) + (sx as f32 + 0.5) * 0.25;
                        let py = (y as f32) + (sy as f32 + 0.5) * 0.25;
                        let u = px * inv - 1.0;
                        let v = py * inv - 1.0;
                        let d = glyph_sdf(kind, u, v);
                        coverage += smoothstep(aa_width, -aa_width, d);
                    }
                }
                coverage *= 1.0 / 16.0;
                let alpha = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
                let idx = ((y * size + x) * 4) as usize;
                if alpha > 0 {
                    rgba[idx] = rgb[0];
                    rgba[idx + 1] = rgb[1];
                    rgba[idx + 2] = rgb[2];
                    rgba[idx + 3] = alpha;
                }
            }
        }
        rgba
    }

    fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
        let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn glyph_sdf(kind: GlyphKind, u: f32, v: f32) -> f32 {
        match kind {
            GlyphKind::Play => {
                // Optically centered right-pointing rounded triangle
                sd_triangle([u, v], [-0.42, -0.56], [-0.42, 0.56], [0.56, 0.0]) - 0.055
            }
            GlyphKind::Pause => {
                let left = sd_round_box(u + 0.27, v, 0.13, 0.54, 0.055);
                let right = sd_round_box(u - 0.27, v, 0.13, 0.54, 0.055);
                left.min(right)
            }
            GlyphKind::Prev => {
                let bar = sd_round_box(u + 0.48, v, 0.085, 0.52, 0.035);
                let tri = sd_triangle([u, v], [-0.30, 0.0], [0.52, -0.50], [0.52, 0.50]) - 0.04;
                bar.min(tri)
            }
            GlyphKind::Next => {
                let tri = sd_triangle([u, v], [-0.52, -0.50], [-0.52, 0.50], [0.30, 0.0]) - 0.04;
                let bar = sd_round_box(u - 0.48, v, 0.085, 0.52, 0.035);
                tri.min(bar)
            }
            GlyphKind::HeartFilled => {
                let hx = u * 0.96;
                let hy = -v * 0.96 + 0.56;
                sd_heart_iq(hx, hy) / 0.96
            }
            GlyphKind::HeartOutline => {
                let hx = u * 0.98;
                let hy = -v * 0.98 + 0.56;
                let d = sd_heart_iq(hx, hy) / 0.98;
                d.abs() - 0.085
            }
        }
    }

    fn sd_round_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
        let qx = px.abs() - (bx - r);
        let qy = py.abs() - (by - r);
        let ox = qx.max(0.0);
        let oy = qy.max(0.0);
        (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
    }

    /// Exact 2D triangle signed distance function (Inigo Quilez).
    fn sd_triangle(p: [f32; 2], p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]) -> f32 {
        let sub = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
        let dot = |a: [f32; 2], b: [f32; 2]| a[0] * b[0] + a[1] * b[1];

        let e0 = sub(p1, p0);
        let e1 = sub(p2, p1);
        let e2 = sub(p0, p2);
        let v0 = sub(p, p0);
        let v1 = sub(p, p1);
        let v2 = sub(p, p2);

        let clamp_proj = |v: [f32; 2], e: [f32; 2]| {
            let t = (dot(v, e) / dot(e, e)).clamp(0.0, 1.0);
            [v[0] - e[0] * t, v[1] - e[1] * t]
        };

        let pq0 = clamp_proj(v0, e0);
        let pq1 = clamp_proj(v1, e1);
        let pq2 = clamp_proj(v2, e2);

        let s = (e0[0] * e2[1] - e0[1] * e2[0]).signum();
        let d0 = [dot(pq0, pq0), s * (v0[0] * e0[1] - v0[1] * e0[0])];
        let d1 = [dot(pq1, pq1), s * (v1[0] * e1[1] - v1[1] * e1[0])];
        let d2 = [dot(pq2, pq2), s * (v2[0] * e2[1] - v2[1] * e2[0])];

        let min_x = d0[0].min(d1[0]).min(d2[0]);
        let min_y = d0[1].min(d1[1]).min(d2[1]);
        -min_x.sqrt() * min_y.signum()
    }

    /// Exact 2D heart signed distance function (Inigo Quilez, y-up, tip at (0,0)).
    fn sd_heart_iq(px: f32, py: f32) -> f32 {
        let x = px.abs();
        let y = py;
        if y + x > 1.0 {
            let dx = x - 0.25;
            let dy = y - 0.75;
            (dx * dx + dy * dy).sqrt() - std::f32::consts::SQRT_2 / 4.0
        } else {
            let dx1 = x;
            let dy1 = y - 1.0;
            let d1 = dx1 * dx1 + dy1 * dy1;
            let m = 0.5 * (x + y).max(0.0);
            let dx2 = x - m;
            let dy2 = y - m;
            let d2 = dx2 * dx2 + dy2 * dy2;
            d1.min(d2).sqrt() * (x - y).signum()
        }
    }

    #[cfg(test)]
    mod win_tests {
        use super::*;

        #[test]
        fn renders_and_creates_all_taskbar_hicons_cleanly() {
            let glyphs = [
                GlyphKind::HeartOutline,
                GlyphKind::HeartFilled,
                GlyphKind::Prev,
                GlyphKind::Play,
                GlyphKind::Pause,
                GlyphKind::Next,
            ];
            for kind in glyphs {
                let rgba = render_glyph_rgba(32, kind, [255, 255, 255]);
                assert_eq!(rgba.len(), 32 * 32 * 4);

                // Corners must stay transparent (glyph nicely padded inside button)
                assert_eq!(rgba[3], 0);
                assert_eq!(rgba[(31 * 4) + 3], 0);
                assert_eq!(rgba[((31 * 32) * 4) + 3], 0);
                assert_eq!(rgba[((31 * 32 + 31) * 4) + 3], 0);

                // Must contain opaque pixels
                let opaque = rgba.chunks_exact(4).filter(|p| p[3] > 200).count();
                assert!(opaque >= 60, "expected visible glyph pixels, got {opaque}");

                let hicon = create_hicon_from_rgba(32, &rgba);
                assert!(hicon.is_some(), "CreateIconIndirect failed");
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{TaskbarAction, TaskbarPlaybackState};

    pub struct TaskbarControls;

    impl TaskbarControls {
        pub fn new(_cc: &eframe::CreationContext<'_>) -> Option<Self> {
            None
        }

        pub fn drain_actions(&mut self, _current_state: TaskbarPlaybackState) -> Vec<TaskbarAction> {
            Vec::new()
        }

        pub fn needs_fallback_wakeup(&self) -> bool {
            false
        }

        pub fn sync(&mut self, _state: TaskbarPlaybackState) {}
    }
}

pub use imp::TaskbarControls;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_button_ids_and_encodes_tooltips() {
        assert_eq!(
            TaskbarAction::from_button_id(BTN_FAVORITE),
            Some(TaskbarAction::ToggleFavorite)
        );
        assert_eq!(
            TaskbarAction::from_button_id(BTN_PREV),
            Some(TaskbarAction::Previous)
        );
        assert_eq!(
            TaskbarAction::from_button_id(BTN_PLAY_PAUSE),
            Some(TaskbarAction::TogglePlay)
        );
        assert_eq!(
            TaskbarAction::from_button_id(BTN_NEXT),
            Some(TaskbarAction::Next)
        );
        assert_eq!(TaskbarAction::from_button_id(9999), None);

        let tip = encode_tooltip("Canción anterior");
        assert_eq!(tip[259], 0);
        let decoded: String = tip
            .iter()
            .take_while(|&&c| c != 0)
            .copied()
            .collect::<Vec<_>>()
            .pipe_utf16();
        assert_eq!(decoded, "Canción anterior");

        let long = "a".repeat(400);
        let truncated = encode_tooltip(&long);
        assert_eq!(truncated[258], b'a' as u16);
        assert_eq!(truncated[259], 0);
    }

    trait PipeUtf16 {
        fn pipe_utf16(self) -> String;
    }

    impl PipeUtf16 for Vec<u16> {
        fn pipe_utf16(self) -> String {
            String::from_utf16(&self).unwrap()
        }
    }
}
