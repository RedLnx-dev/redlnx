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

//! Diagnostic timing trace behind the `diag-trace` feature: one `key=value`
//! line per render event in `trace.log` beside `client.log`, local only and
//! never sent anywhere. Without the feature [`trace_event!`] expands to code
//! that never runs, [`switch_begin`] is empty and no file is opened.
//!
//! Every line starts `t_ms=<since init> sw=<photo switch> sw_ms=<since that
//! switch's open request> thread=<name> ev=<event>`, then the event's fields.

use std::borrow::Cow;
use std::fmt;

/// One event line: `trace_event!("route", "reason={} target={}", a, b)`. The
/// arguments are evaluated only in a `diag-trace` build.
#[cfg(feature = "diag-trace")]
#[macro_export]
macro_rules! trace_event {
    ($ev:expr, $($fields:tt)+) => {
        $crate::trace::write($ev, ::core::format_args!($($fields)+))
    };
}

/// One event line: `trace_event!("route", "reason={} target={}", a, b)`. The
/// arguments are evaluated only in a `diag-trace` build.
#[cfg(not(feature = "diag-trace"))]
#[macro_export]
macro_rules! trace_event {
    ($ev:expr, $($fields:tt)+) => {
        if false {
            $crate::trace::discard(::core::format_args!($($fields)+));
        }
    };
}

#[doc(hidden)]
#[inline(always)]
pub fn discard(_: fmt::Arguments<'_>) {}

/// A field value as one token: quoted when it holds whitespace or a quote.
pub fn quoted(value: &str) -> Cow<'_, str> {
    if !value.is_empty() && !value.contains(|c: char| c.is_whitespace() || c == '"') {
        return Cow::Borrowed(value);
    }
    let flat: String = value
        .chars()
        .map(|c| match c {
            '"' => '\'',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect();
    Cow::Owned(format!("\"{flat}\""))
}

/// Open `path` for this session; a previous file becomes `*.previous.log`.
#[cfg(feature = "diag-trace")]
pub fn init(path: &std::path::Path) -> std::io::Result<()> {
    imp::init(path)
}

#[cfg(feature = "diag-trace")]
pub fn write(ev: &str, fields: fmt::Arguments<'_>) {
    imp::write(ev, fields);
}

/// A photo switch starts: the open request of `photo` is `sw_ms=0` of the
/// lines that follow.
#[inline(always)]
pub fn switch_begin(photo: &std::path::Path) {
    #[cfg(feature = "diag-trace")]
    imp::switch_begin(photo);
    #[cfg(not(feature = "diag-trace"))]
    let _ = photo;
}

#[cfg(feature = "diag-trace")]
mod imp {
    use std::fmt::{self, Write as _};
    use std::fs::{self, File};
    use std::io::{LineWriter, Write as _};
    use std::path::Path;
    use std::sync::{Mutex, OnceLock, PoisonError};
    use std::time::Instant;

    struct Sink {
        out: LineWriter<File>,
        started: Instant,
        switch: u64,
        switch_at: Option<Instant>,
    }

    static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

    pub(super) fn init(path: &Path) -> std::io::Result<()> {
        if SINK.get().is_some() {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        if path.exists() {
            let _ = fs::rename(path, path.with_extension("previous.log"));
        }
        let out = LineWriter::new(File::create(path)?);
        let _ = SINK.set(Mutex::new(Sink {
            out,
            started: Instant::now(),
            switch: 0,
            switch_at: None,
        }));
        write(
            "session",
            format_args!(
                "os={} arch={}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        );
        Ok(())
    }

    pub(super) fn switch_begin(photo: &Path) {
        let Some(sink) = SINK.get() else {
            return;
        };
        {
            let mut sink = sink.lock().unwrap_or_else(PoisonError::into_inner);
            sink.switch += 1;
            sink.switch_at = Some(Instant::now());
        }
        let name = photo.file_name().unwrap_or_default().to_string_lossy();
        write(
            "switch",
            format_args!("stage=request photo={}", super::quoted(&name)),
        );
    }

    pub(super) fn write(ev: &str, fields: fmt::Arguments<'_>) {
        let Some(sink) = SINK.get() else {
            return;
        };
        let now = Instant::now();
        let mut body = String::with_capacity(256);
        let _ = body.write_fmt(fields);
        let body = body.replace(['\n', '\r'], " ");
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("-").replace(' ', "_");
        let mut sink = sink.lock().unwrap_or_else(PoisonError::into_inner);
        let t_ms = now.saturating_duration_since(sink.started).as_secs_f64() * 1e3;
        let sw_ms = sink.switch_at.map_or_else(
            || "-".to_owned(),
            |at| {
                format!(
                    "{:.1}",
                    now.saturating_duration_since(at).as_secs_f64() * 1e3
                )
            },
        );
        let switch = sink.switch;
        let _ = writeln!(
            sink.out,
            "t_ms={t_ms:.1} sw={switch} sw_ms={sw_ms} thread={thread} ev={ev} {body}"
        );
    }
}
