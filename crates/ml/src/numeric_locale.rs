// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

/// Keep native ONNX shader literals independent of the desktop's decimal separator.
/// Only the calling thread's numeric locale changes, including during unwinding.
/// ORT 1.24 uses locale-sensitive C++ float formatting in fused Conv WGSL;
/// GTK's numeric locale would turn `f32(0.2)` into an invalid comma literal.
pub fn with_onnx_numeric_locale<T>(run: impl FnOnce() -> T) -> std::io::Result<T> {
    #[cfg(target_os = "linux")]
    let _locale = NumericLocale::enter(c"C")?;
    Ok(run())
}

#[cfg(target_os = "linux")]
pub(crate) struct NumericLocale {
    previous: libc::locale_t,
    current: libc::locale_t,
    // uselocale state belongs to the thread that entered the scope.
    _thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}

#[cfg(target_os = "linux")]
impl NumericLocale {
    pub(crate) fn enter(name: &std::ffi::CStr) -> std::io::Result<Self> {
        // Duplicate the active locale so time, messages and other categories
        // retain their values. newlocale may consume its base on success.
        unsafe {
            let previous = libc::uselocale(std::ptr::null_mut());
            let base = libc::duplocale(previous);
            if base.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let current = libc::newlocale(libc::LC_NUMERIC_MASK, name.as_ptr(), base);
            if current.is_null() {
                let error = std::io::Error::last_os_error();
                libc::freelocale(base);
                return Err(error);
            }
            if libc::uselocale(current).is_null() {
                let error = std::io::Error::last_os_error();
                libc::freelocale(current);
                return Err(error);
            }
            Ok(Self {
                previous,
                current,
                _thread_bound: std::marker::PhantomData,
            })
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for NumericLocale {
    fn drop(&mut self) {
        // previous remains alive for this lexical scope, including nested calls.
        unsafe {
            libc::uselocale(self.previous);
            libc::freelocale(self.current);
        }
    }
}
