use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const CLASS: &str = "OrangeTestSurface";
unsafe extern "system" fn paint(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut area = RECT::default();
                let _ = GetClientRect(hwnd, &mut area);
                let colour = match GetWindowLongPtrW(hwnd, GWLP_USERDATA) {
                    0 => 0x2020dc,
                    2 => 0,
                    _ => 0x28dc28,
                };
                let brush = CreateSolidBrush(COLORREF(colour));
                FillRect(hdc, &area, brush);
                let _ = DeleteObject(brush.into());
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_APP => {
                match w.0 {
                    1 | 4 => {
                        let large = w.0 == 1;
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, isize::from(large));
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            0,
                            0,
                            if large { 360 } else { 320 },
                            if large { 220 } else { 180 },
                            SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER,
                        );
                    }
                    5..=7 => {
                        let colour = match w.0 {
                            5 => 1,
                            7 => 2,
                            _ => 0,
                        };
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, colour);
                    }
                    2 => {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    _ => {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                }
                // A colour change is one complete paint, without a separate
                // erase frame between the old and new colours.
                if w.0 != 2 {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    let _ = UpdateWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

struct TestWindow {
    hwnd: HWND,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl TestWindow {
    fn open() -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || unsafe {
            let instance = GetModuleHandleW(None).unwrap().into();
            let class = w!("OrangeTestSurface");
            let wc = WNDCLASSW {
                hInstance: instance,
                lpszClassName: class,
                lpfnWndProc: Some(paint),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class,
                w!("Orange Streaming capture test"),
                WS_POPUP,
                48,
                48,
                320,
                180,
                None,
                None,
                Some(instance),
                None,
            )
            .unwrap();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(hwnd);
            tx.send(hwnd.0 as usize).unwrap();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                DispatchMessageW(&msg);
            }
            let _ = UnregisterClassW(class, Some(instance));
        });
        let hwnd = HWND(rx.recv_timeout(Duration::from_secs(5)).unwrap() as *mut _);
        Self {
            hwnd,
            thread: Some(thread),
        }
    }
    fn target(&self) -> Target {
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(self.hwnd, Some(&mut process)) };
        assert_eq!(process, std::process::id());
        Target::Window {
            handle: self.hwnd.0 as u64,
            process,
            thread,
            class: CLASS.into(),
        }
    }
    fn change(&self, n: usize) {
        unsafe {
            // Measure from the completed window command, never from an
            // arbitrarily delayed post to the UI queue.
            let sent = SendMessageTimeoutW(
                self.hwnd, WM_APP, WPARAM(n), LPARAM(0), SMTO_ABORTIFHUNG, 2000, None,
            );
            assert_ne!(sent.0, 0, "test window did not acknowledge command {n}");
        }
    }
}
impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
