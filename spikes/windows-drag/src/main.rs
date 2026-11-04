#[cfg(not(windows))]
fn main() {
    println!("windows-drag-spike requires Windows");
}

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(windows)]
mod win {
    use std::mem::{size_of, ManuallyDrop};
    use std::path::Path;
    use std::ptr;
    use std::sync::atomic::{AtomicU64, Ordering};

    use windows::core::{implement, w, Result};
    use windows::Win32::Foundation::{
        E_INVALIDARG, E_NOTIMPL, FALSE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, TRUE, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DrawTextW, EndPaint, FillRect, GetStockObject, SelectObject, SetBkMode,
        UpdateWindow, DEFAULT_GUI_FONT, DT_LEFT, DT_NOPREFIX, DT_TOP, DT_WORDBREAK, HBRUSH,
        PAINTSTRUCT, TRANSPARENT, WHITE_BRUSH,
    };
    use windows::Win32::System::Com::{
        IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA,
        DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{
        IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
        ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetClientRect, GetMessageW, PostQuitMessage, RegisterClassW, SetWindowsHookExW, ShowWindow,
        TranslateMessage, UnhookWindowsHookEx, HHOOK, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT,
        SW_SHOWNORMAL, WH_MOUSE_LL, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    const WINDOW_TITLE: &str = "Portal drag spike - drop files or folders here";
    const INSTRUCTIONS: &str = "Drop files or folders onto this window.\n\
        \n\
        Sources worth trying: Explorer, the desktop, Chrome downloads,\n\
        a zipped folder view, and Explorer run as administrator.\n\
        \n\
        Every drop is logged to the console that started this spike:\n\
        paths, file-or-folder, coordinates and counts. Nothing is\n\
        opened, copied or read. Close this window to print the summary.";

    static HOOK_CALLS: AtomicU64 = AtomicU64::new(0);
    static HOOK_INJECTED: AtomicU64 = AtomicU64::new(0);
    static DRAG_ENTERS: AtomicU64 = AtomicU64::new(0);
    static DRAG_OVERS: AtomicU64 = AtomicU64::new(0);
    static DRAG_LEAVES: AtomicU64 = AtomicU64::new(0);
    static DROP_EVENTS: AtomicU64 = AtomicU64::new(0);
    static PATHS_SEEN: AtomicU64 = AtomicU64::new(0);

    fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    fn kind(path: &str) -> &'static str {
        let path = Path::new(path);
        if path.is_dir() {
            "dir"
        } else if path.is_file() {
            "file"
        } else {
            "missing"
        }
    }

    #[implement(IDropTarget)]
    struct PortalDropTarget;

    impl IDropTarget_Impl for PortalDropTarget_Impl {
        fn DragEnter(
            &self,
            pdataobj: Option<&IDataObject>,
            grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            unsafe {
                *pdweffect = DROPEFFECT_COPY;
            }
            bump(&DRAG_ENTERS);
            let paths = unsafe { extract_drop_paths(pdataobj) };
            println!(
                "drag_enter=1 keys={} at={},{} offered_paths={} effect=copy",
                grfkeystate.0,
                pt.x,
                pt.y,
                paths.len()
            );
            Ok(())
        }

        fn DragOver(
            &self,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            _pt: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            unsafe {
                *pdweffect = DROPEFFECT_COPY;
            }
            bump(&DRAG_OVERS);
            Ok(())
        }

        fn DragLeave(&self) -> Result<()> {
            bump(&DRAG_LEAVES);
            println!("drag_leave=1");
            Ok(())
        }

        fn Drop(
            &self,
            pdataobj: Option<&IDataObject>,
            grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            unsafe {
                *pdweffect = DROPEFFECT_COPY;
            }
            bump(&DROP_EVENTS);
            let paths = unsafe { extract_drop_paths(pdataobj) };
            println!(
                "drop=received keys={} at={},{} count={}",
                grfkeystate.0,
                pt.x,
                pt.y,
                paths.len()
            );
            if paths.is_empty() {
                println!("drop_data=no_paths_available");
            }
            for path in paths {
                bump(&PATHS_SEEN);
                println!("drop_path={path} kind={}", kind(&path));
            }
            println!("drop_effect=copy");
            Ok(())
        }
    }

    /// A minimal in-process `IDataObject` that offers a synthetic `CF_HDROP`.
    ///
    /// This exists so the self-test exercises the same extraction path a real
    /// shell drop uses: `GetData(FORMATETC)` -> `STGMEDIUM` -> `CF_HDROP` ->
    /// `DragQueryFileW`. The payload is copied into moveable global memory, so
    /// `ReleaseStgMedium` frees it exactly as it would for Explorer.
    #[implement(IDataObject)]
    struct SyntheticFiles {
        bytes: Vec<u8>,
    }

    impl IDataObject_Impl for SyntheticFiles_Impl {
        fn GetData(&self, pformatetcin: *const FORMATETC) -> Result<STGMEDIUM> {
            unsafe {
                let format = *pformatetcin;
                if format.cfFormat != CF_HDROP.0 || format.tymed != TYMED_HGLOBAL.0 as u32 {
                    return Err(E_INVALIDARG.into());
                }
                let size = self.bytes.len();
                let global = GlobalAlloc(GMEM_MOVEABLE, size)?;
                let target = GlobalLock(global);
                if target.is_null() {
                    return Err(E_INVALIDARG.into());
                }
                ptr::copy_nonoverlapping(self.bytes.as_ptr(), target as *mut u8, size);
                let _ = GlobalUnlock(global);
                Ok(STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: global },
                    pUnkForRelease: ManuallyDrop::new(None),
                })
            }
        }

        fn GetDataHere(
            &self,
            _pformatetc: *const FORMATETC,
            _pmedium: *mut STGMEDIUM,
        ) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn QueryGetData(&self, _pformatetc: *const FORMATETC) -> windows::core::HRESULT {
            E_NOTIMPL
        }

        fn GetCanonicalFormatEtc(
            &self,
            _pformatectin: *const FORMATETC,
            _pformatectout: *mut FORMATETC,
        ) -> windows::core::HRESULT {
            E_NOTIMPL
        }

        fn SetData(
            &self,
            _pformatetc: *const FORMATETC,
            _pmedium: *const STGMEDIUM,
            _frelease: windows::Win32::Foundation::BOOL,
        ) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumFormatEtc(&self, _dwdirection: u32) -> Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }

        fn DAdvise(
            &self,
            _pformatetc: *const FORMATETC,
            _advf: u32,
            _padvsink: Option<&IAdviseSink>,
        ) -> Result<u32> {
            Err(E_NOTIMPL.into())
        }

        fn DUnadvise(&self, _dwconnection: u32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            if info.flags & LLMHF_INJECTED != 0 {
                bump(&HOOK_INJECTED);
            }
            let _ = info.pt;
            bump(&HOOK_CALLS);
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            0x000F => {
                // WM_PAINT
                paint(hwnd);
                LRESULT(0)
            }
            0x0010 => {
                // WM_CLOSE: leave the window alive so RevokeDragDrop still sees a
                // real HWND; the owner destroys it after the loop unwinds.
                PostQuitMessage(0);
                LRESULT(0)
            }
            0x0002 => {
                // WM_DESTROY
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn paint(hwnd: HWND) {
        let mut paint_struct = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut paint_struct);
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        FillRect(hdc, &client, HBRUSH(GetStockObject(WHITE_BRUSH).0));
        SetBkMode(hdc, TRANSPARENT);
        let previous_font = SelectObject(hdc, GetStockObject(DEFAULT_GUI_FONT));
        let mut text: Vec<u16> = INSTRUCTIONS.encode_utf16().collect();
        let mut text_rect = RECT {
            left: client.left + 14,
            top: client.top + 12,
            right: client.right - 14,
            bottom: client.bottom - 12,
        };
        DrawTextW(
            hdc,
            &mut text,
            &mut text_rect,
            DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(hdc, previous_font);
        let _ = EndPaint(hwnd, &paint_struct);
    }

    unsafe fn hidden_window(instance: HINSTANCE) -> Result<HWND> {
        let class = w!("PortalSpikeWindowClass");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        let _atom = RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("PortalSpikeWindowClass"),
            w!("Portal spike"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            None,
        )
    }

    unsafe fn visible_window(instance: HINSTANCE) -> Result<HWND> {
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: w!("PortalSpikeDropWindow"),
            ..Default::default()
        };
        let _atom = RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("PortalSpikeDropWindow"),
            w!("Portal drag spike - drop files or folders here"),
            WS_OVERLAPPEDWINDOW,
            120,
            120,
            620,
            320,
            None,
            None,
            instance,
            None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = UpdateWindow(hwnd);
        Ok(hwnd)
    }

    /// Build the bytes of a wide-character `CF_HDROP` for the given paths.
    unsafe fn hdrop_bytes(paths: &[&str]) -> Vec<u8> {
        let mut wide: Vec<u16> = Vec::new();
        for path in paths {
            wide.extend(path.encode_utf16());
            wide.push(0);
        }
        wide.push(0);
        let header = size_of::<DROPFILES>();
        let mut buffer = vec![0u8; header + wide.len() * size_of::<u16>()];
        let files = DROPFILES {
            pFiles: header as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: FALSE,
            fWide: TRUE,
        };
        ptr::write_unaligned(buffer.as_mut_ptr() as *mut DROPFILES, files);
        let payload = wide.as_ptr() as *const u8;
        ptr::copy_nonoverlapping(
            payload,
            buffer.as_mut_ptr().add(header),
            wide.len() * size_of::<u16>(),
        );
        buffer
    }

    unsafe fn synthetic_hdrop(path: &str) -> (Vec<u8>, HDROP) {
        let mut buffer = hdrop_bytes(&[path]);
        let hdrop = HDROP(buffer.as_mut_ptr() as *mut core::ffi::c_void);
        (buffer, hdrop)
    }

    unsafe fn read_hdrop_paths(hdrop: HDROP) -> Vec<String> {
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        (0..count)
            .map(|index| {
                let length = DragQueryFileW(hdrop, index, None);
                let mut buffer = vec![0u16; length as usize + 1];
                let written = DragQueryFileW(hdrop, index, Some(&mut buffer));
                String::from_utf16_lossy(&buffer[..written as usize])
            })
            .collect()
    }

    unsafe fn read_hdrop(hdrop: HDROP) -> String {
        read_hdrop_paths(hdrop)
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    /// The extraction path used for real drops: pull `CF_HDROP` out of the
    /// shell's `IDataObject`, read every path, then release the medium.
    unsafe fn extract_drop_paths(data: Option<&IDataObject>) -> Vec<String> {
        let Some(data) = data else {
            return Vec::new();
        };
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let Ok(mut medium) = data.GetData(&format) else {
            return Vec::new();
        };
        let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            read_hdrop_paths(HDROP(medium.u.hGlobal.0))
        } else {
            Vec::new()
        };
        ReleaseStgMedium(&mut medium);
        paths
    }

    unsafe fn pump_messages() {
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    pub fn run() {
        let interactive = std::env::args()
            .skip(1)
            .any(|argument| argument == "--interactive" || argument == "-i");
        println!("spike=windows-drag");
        println!("os={}", std::env::consts::OS);
        println!(
            "mode={}",
            if interactive {
                "interactive"
            } else {
                "self_test"
            }
        );

        unsafe {
            match OleInitialize(None) {
                Ok(()) => println!("ole_initialize=ok"),
                Err(error) => {
                    println!("ole_initialize=failed code={}", error.code().0);
                    return;
                }
            }

            if !self_test() {
                OleUninitialize();
                return;
            }

            let instance = match GetModuleHandleW(None) {
                Ok(handle) => HINSTANCE::from(handle),
                Err(error) => {
                    println!("get_module_handle=failed code={}", error.code().0);
                    OleUninitialize();
                    return;
                }
            };

            if interactive {
                run_interactive(instance);
            } else {
                run_registration_probe(instance);
            }

            OleUninitialize();
        }
    }

    /// Machine-checkable checks that need no human drag.
    unsafe fn self_test() -> bool {
        let (buffer, hdrop) = synthetic_hdrop("C:\\Users\\Public\\portal-spike.txt");
        println!("dropfiles_size={}", size_of::<DROPFILES>());
        println!("dropfiles_head={:02x?}", &buffer[..24]);
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        let parsed = read_hdrop(hdrop);
        println!("hdrop_count={count}");
        println!(
            "hdrop_wide={}",
            parsed == "C:\\Users\\Public\\portal-spike.txt"
        );
        println!("hdrop_parsed={parsed}");
        drop(buffer);

        let offered = [
            "C:\\Users\\Public\\portal-spike.txt",
            "C:\\Users\\Public\\portal-spike-2.txt",
            "C:\\Users\\Public\\portal-spike-folder",
        ];
        let payload = hdrop_bytes(&offered);
        let source: IDataObject = SyntheticFiles { bytes: payload }.into();
        let extracted = extract_drop_paths(Some(&source));
        let ordered = extracted
            .iter()
            .map(String::as_str)
            .eq(offered.iter().copied());
        println!("drop_object_extract_count={}", extracted.len());
        println!("drop_object_extract_ordered={ordered}");
        if let Some(first) = extracted.first() {
            println!("drop_object_extract_first={first}");
        }
        println!(
            "drop_object_extract_nohdrop={}",
            extract_drop_paths(None).is_empty()
        );

        let ok = count == 1
            && parsed == "C:\\Users\\Public\\portal-spike.txt"
            && extracted.len() == offered.len()
            && ordered;
        println!("self_test={}", if ok { "pass" } else { "fail" });
        ok
    }

    unsafe fn run_registration_probe(instance: HINSTANCE) {
        match hidden_window(instance) {
            Ok(hwnd) => {
                let target: IDropTarget = PortalDropTarget.into();
                match RegisterDragDrop(hwnd, &target) {
                    Ok(()) => {
                        println!("register_drag_drop=ok");
                        println!("revoke_drag_drop={}", RevokeDragDrop(hwnd).is_ok());
                    }
                    Err(error) => println!("register_drag_drop=failed code={}", error.code().0),
                }
                let _ = DestroyWindow(hwnd);
            }
            Err(error) => println!("create_hidden_window=failed code={}", error.code().0),
        }

        let hook: Result<HHOOK> = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0);
        match &hook {
            Ok(_) => {
                println!("mouse_hook_install=ok");
                if let Ok(hook) = hook {
                    println!("mouse_hook_uninstall={}", UnhookWindowsHookEx(hook).is_ok());
                }
            }
            Err(error) => println!("mouse_hook_install=failed code={}", error.code().0),
        }

        println!("hook_calls={}", HOOK_CALLS.load(Ordering::Relaxed));
        println!("cross_app_delivery=needs_interactive_mode");
        println!("elevated_source=needs_interactive_mode");
        println!("drop_delivery_hint=rerun with --interactive");
    }

    unsafe fn run_interactive(instance: HINSTANCE) {
        let hwnd = match visible_window(instance) {
            Ok(hwnd) => hwnd,
            Err(error) => {
                println!("create_window=failed code={}", error.code().0);
                return;
            }
        };
        println!("window_title={WINDOW_TITLE}");
        println!("interactive_window=ok");

        let target: IDropTarget = PortalDropTarget.into();
        match RegisterDragDrop(hwnd, &target) {
            Ok(()) => println!("register_drag_drop=ok"),
            Err(error) => {
                println!("register_drag_drop=failed code={}", error.code().0);
                let _ = DestroyWindow(hwnd);
                return;
            }
        }

        let hook: Result<HHOOK> = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0);
        match &hook {
            Ok(_) => println!("mouse_hook_install=ok"),
            Err(error) => println!("mouse_hook_install=failed code={}", error.code().0),
        }

        println!("awaiting_drop=1");
        pump_messages();

        println!("dragged_in={}", DRAG_ENTERS.load(Ordering::Relaxed));
        println!("drag_over_events={}", DRAG_OVERS.load(Ordering::Relaxed));
        println!("dragged_out={}", DRAG_LEAVES.load(Ordering::Relaxed));
        println!("drop_events={}", DROP_EVENTS.load(Ordering::Relaxed));
        println!("paths_seen={}", PATHS_SEEN.load(Ordering::Relaxed));
        println!("hook_calls={}", HOOK_CALLS.load(Ordering::Relaxed));
        println!(
            "hook_injected_calls={}",
            HOOK_INJECTED.load(Ordering::Relaxed)
        );
        println!("revoke_drag_drop={}", RevokeDragDrop(hwnd).is_ok());
        if let Ok(hook) = hook {
            println!("mouse_hook_uninstall={}", UnhookWindowsHookEx(hook).is_ok());
        }
        let _ = DestroyWindow(hwnd);
        println!("exit=clean");
    }
}
