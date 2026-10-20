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
    use std::mem::size_of;
    use std::ptr;
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows::core::{implement, w, Result};
    use windows::Win32::Foundation::{
        FALSE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, TRUE, WPARAM,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Ole::{
        IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
        RevokeDragDrop, DROPEFFECT, DROPEFFECT_COPY,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW,
        SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, MSLLHOOKSTRUCT, WH_MOUSE_LL,
        WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
    };

    static HOOK_CALLS: AtomicU64 = AtomicU64::new(0);

    #[implement(IDropTarget)]
    struct PortalDropTarget;

    impl IDropTarget_Impl for PortalDropTarget_Impl {
        fn DragEnter(
            &self,
            _pdataobj: Option<&windows::Win32::System::Com::IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            _pt: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            unsafe {
                *pdweffect = DROPEFFECT_COPY;
            }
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
            Ok(())
        }

        fn DragLeave(&self) -> Result<()> {
            Ok(())
        }

        fn Drop(
            &self,
            _pdataobj: Option<&windows::Win32::System::Com::IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            _pt: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            unsafe {
                *pdweffect = DROPEFFECT_COPY;
            }
            Ok(())
        }
    }

    unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let _ = info.pt;
            HOOK_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe fn hidden_window() -> Result<HWND> {
        let instance = GetModuleHandleW(None)?;
        let class = w!("PortalSpikeWindowClass");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: HINSTANCE::from(instance),
            lpszClassName: class,
            ..Default::default()
        };
        let _atom = RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("PortalSpikeWindowClass"),
            w!("Portal spike"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            HINSTANCE::from(instance),
            None,
        )
    }

    unsafe fn synthetic_hdrop(path: &str) -> (Vec<u8>, HDROP) {
        let mut wide: Vec<u16> = path.encode_utf16().collect();
        wide.extend([0, 0]);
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
        let hdrop = HDROP(buffer.as_mut_ptr() as *mut core::ffi::c_void);
        (buffer, hdrop)
    }

    unsafe fn read_hdrop(hdrop: HDROP) -> String {
        let length = DragQueryFileW(hdrop, 0, None);
        let mut buffer = vec![0u16; length as usize + 1];
        let written = DragQueryFileW(hdrop, 0, Some(&mut buffer));
        String::from_utf16_lossy(&buffer[..written as usize])
    }

    pub fn run() {
        println!("spike=windows-drag");
        println!("os={}", std::env::consts::OS);

        unsafe {
            match OleInitialize(None) {
                Ok(()) => println!("ole_initialize=ok"),
                Err(error) => {
                    println!("ole_initialize=failed code={}", error.code().0);
                    return;
                }
            }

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

            let window = hidden_window();
            match &window {
                Ok(hwnd) => {
                    let target: IDropTarget = PortalDropTarget.into();
                    match RegisterDragDrop(*hwnd, &target) {
                        Ok(()) => {
                            println!("register_drag_drop=ok");
                            println!("revoke_drag_drop={}", RevokeDragDrop(*hwnd).is_ok());
                        }
                        Err(error) => println!("register_drag_drop=failed code={}", error.code().0),
                    }
                    let _ = DestroyWindow(*hwnd);
                }
                Err(error) => println!("create_hidden_window=failed code={}", error.code().0),
            }

            let hook: Result<HHOOK> = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0);
            match hook {
                Ok(hook) => {
                    println!("mouse_hook_install=ok");
                    println!("mouse_hook_uninstall={}", UnhookWindowsHookEx(hook).is_ok());
                }
                Err(error) => println!("mouse_hook_install=failed code={}", error.code().0),
            }

            println!("hook_calls={}", HOOK_CALLS.load(Ordering::Relaxed));
            println!("cross_app_delivery=not_tested_requires_interactive_drag");
            println!("elevated_source=not_tested_requires_uipi_scenario");
            OleUninitialize();
        }
    }
}
