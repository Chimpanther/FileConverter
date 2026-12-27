//! Notice of the end of the Windows session (log off, shut down, restart).
//!
//! `Application.OnSessionEnding` of the original is WPF's answer to
//! `WM_QUERYENDSESSION`. Windows sends that message to top level windows, so a
//! hidden one is created to receive it.

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
    RegisterClassW, SetWindowLongPtrW, WINDOW_EX_STYLE, WM_QUERYENDSESSION, WNDCLASSW, WS_POPUP,
};
use windows::core::w;

use std::rc::Rc;

type Handler = Box<dyn Fn()>;

/// Calls a handler on the creating thread when the session is about to end,
/// while that thread retrieves messages. Dropping it stops the notices.
pub struct SessionEndListener {
    window: HWND,
    /// One count of an `Rc`, owned here; the window holds the same pointer.
    handler: *const Handler,
}

impl std::fmt::Debug for SessionEndListener {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SessionEndListener")
            .field("window", &self.window)
            .finish_non_exhaustive()
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_QUERYENDSESSION {
        // SAFETY: reading the value of our own window.
        let pointer = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const Handler;
        if !pointer.is_null() {
            // SAFETY: a non zero value is the pointer `new` got from
            // `Rc::into_raw`, and the listener holds its count while the value
            // is set. The call takes a count of its own, so that the handler
            // survives if it drops the listener.
            let handler = unsafe {
                Rc::increment_strong_count(pointer);
                Rc::from_raw(pointer)
            };
            handler();
        }
        // The session may end.
        return LRESULT(1);
    }
    // SAFETY: the arguments are the ones this procedure was called with.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

impl SessionEndListener {
    /// # Errors
    ///
    /// When the window cannot be created.
    pub fn new(handler: impl Fn() + 'static) -> windows::core::Result<Self> {
        let class_name = w!("FileConverterSessionEnd");
        // SAFETY: a null name asks for the handle of the running program.
        let instance = HINSTANCE(unsafe { GetModuleHandleW(None) }?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class_name,
            ..WNDCLASSW::default()
        };
        // SAFETY: `class` and its static name are valid for the call. It fails
        // when the class is already registered, which is as good; any other
        // failure makes the creation below fail.
        unsafe { RegisterClassW(&class) };
        // Not a message-only window: those get no broadcasts.
        // SAFETY: the class name is static, and no parent, menu or parameter
        // is passed.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class_name,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
        }?;
        let handler: Handler = Box::new(handler);
        let handler = Rc::into_raw(Rc::new(handler));
        // SAFETY: the window is ours; its procedure reads this value as a
        // `Handler` pointer.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, handler as isize) };
        Ok(Self { window, handler })
    }
}

impl Drop for SessionEndListener {
    fn drop(&mut self) {
        // SAFETY: the window was created by `new` on this thread (the type is
        // not `Send`). Clearing the value first means the procedure cannot
        // reach the handler any more, and the count is given up once.
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.window);
            drop(Rc::from_raw(self.handler));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_ENDSESSION};

    use super::*;

    #[test]
    #[ignore = "creates a window: under Wine needs a display (xvfb-run)"]
    fn the_query_runs_the_handler_and_lets_the_session_end() {
        let calls = Rc::new(Cell::new(0));
        let seen = Rc::clone(&calls);
        let listener = SessionEndListener::new(move || seen.set(seen.get() + 1)).expect("window");
        let send = |message| {
            // SAFETY: the window is alive and belongs to this thread.
            unsafe { SendMessageW(listener.window, message, None, None) }
        };
        assert_eq!(send(WM_QUERYENDSESSION), LRESULT(1));
        assert_eq!(calls.get(), 1);
        // The handler has run already when the end is announced.
        send(WM_ENDSESSION);
        assert_eq!(calls.get(), 1);

        // A second listener shares the window class.
        let other = SessionEndListener::new(|| {}).expect("window");
        assert_ne!(other.window, listener.window);
    }

    #[test]
    #[ignore = "creates a window: under Wine needs a display (xvfb-run)"]
    fn the_handler_may_drop_its_listener() {
        let listener: Rc<RefCell<Option<SessionEndListener>>> = Rc::default();
        let (held, after) = (Rc::clone(&listener), Rc::new(Cell::new(false)));
        let seen = Rc::clone(&after);
        let created = SessionEndListener::new(move || {
            held.borrow_mut().take();
            // Captured state is still there.
            seen.set(true);
        })
        .expect("window");
        let window = created.window;
        *listener.borrow_mut() = Some(created);
        // SAFETY: the window is alive and belongs to this thread.
        unsafe { SendMessageW(window, WM_QUERYENDSESSION, None, None) };
        assert!(after.get());
        assert!(listener.borrow().is_none());
    }
}
