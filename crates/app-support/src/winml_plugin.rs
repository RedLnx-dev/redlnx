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

//! AMD's MIGraphX plugin on Windows, fetched through Windows ML's provider
//! catalog and copied under the runtime root by a child process. The catalog
//! component may send Microsoft usage data (its licence, section 2a): only
//! that process loads it, and the install deletes it.

use std::path::{Path, PathBuf};

pub const ARG: &str = "--migraphx-plugin-install";
pub const CATALOG_DLL: &str = "Microsoft.Windows.AI.MachineLearning.dll";
#[cfg(target_os = "windows")]
const PACKAGE_DIR: &str = "package";

/// Fetch the plugin into the flavour's pending directory.
pub fn fetch_into(staging: &Path) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let status = std::process::Command::new(executable)
        .arg(ARG)
        .arg(staging)
        .status()
        .map_err(|error| format!("start the MIGraphX plugin install: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "Windows ML did not provide the AMD MIGraphX plugin ({status}): it needs an RDNA 3 \
             or later Radeon, AMD driver 25.10.13.09 or later and Windows 11 24H2 or later."
        ))
    }
}

/// The child side: the package is copied beside the catalog component in
/// `dir` and named in its manifest.
pub fn run_child(dir: Option<String>) -> std::process::ExitCode {
    let Some(dir) = dir.map(PathBuf::from) else {
        eprintln!("usage: {ARG} <plugin directory>");
        return std::process::ExitCode::FAILURE;
    };
    match fetch(&dir) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_os = "windows")]
fn fetch(dir: &Path) -> Result<(), String> {
    let found = catalog::find_migraphx(&dir.join(CATALOG_DLL))?;
    let target = dir.join(PACKAGE_DIR);
    copy_tree(&found.package_root, &target)?;
    let library = found
        .library
        .strip_prefix(&found.package_root)
        .map_err(|_| {
            format!(
                "the plugin {} is outside its package {}",
                found.library.display(),
                found.package_root.display()
            )
        })?;
    let manifest = redlnx_ml::migraphx::PluginManifest {
        ep: found.name,
        library: Path::new(PACKAGE_DIR).join(library),
    };
    let json = serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
    std::fs::write(dir.join(redlnx_ml::migraphx::PLUGIN_MANIFEST), json)
        .map_err(|error| format!("write the plugin manifest: {error}"))?;
    let _ = std::fs::remove_file(dir.join(CATALOG_DLL));
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn fetch(_dir: &Path) -> Result<(), String> {
    Err("the MIGraphX plugin install is Windows-only".to_string())
}

#[cfg(target_os = "windows")]
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|error| format!("create {}: {error}", to.display()))?;
    for entry in
        std::fs::read_dir(from).map_err(|error| format!("read {}: {error}", from.display()))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let source = entry.path();
        let destination = to.join(entry.file_name());
        if entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            copy_tree(&source, &destination)?;
        } else {
            std::fs::copy(&source, &destination)
                .map_err(|error| format!("copy {}: {error}", source.display()))?;
        }
    }
    Ok(())
}

/// The C API of `WinMLEpCatalog.h` (Windows ML 2.5), loaded by path.
#[cfg(target_os = "windows")]
mod catalog {
    use std::ffi::{CStr, c_char, c_void};
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Hresult = i32;
    type Handle = *mut c_void;

    #[repr(C)]
    struct EpInfo {
        name: *const c_char,
        version: *const c_char,
        package_family_name: *const c_char,
        library_path: *const c_char,
        package_root_path: *const c_char,
        ready_state: i32,
        certification: i32,
    }

    const CERTIFIED: i32 = 1;

    type EnumCallback = unsafe extern "system" fn(Handle, *const EpInfo, *mut c_void) -> i32;
    type CatalogCreate = unsafe extern "system" fn(*mut Handle) -> Hresult;
    type CatalogRelease = unsafe extern "system" fn(Handle);
    type CatalogEnum = unsafe extern "system" fn(Handle, EnumCallback, *mut c_void) -> Hresult;
    type EnsureReady = unsafe extern "system" fn(Handle) -> Hresult;
    type PathSize = unsafe extern "system" fn(Handle, *mut usize) -> Hresult;
    type PathRead = unsafe extern "system" fn(Handle, usize, *mut c_char, *mut usize) -> Hresult;

    pub struct Found {
        pub name: String,
        pub library: PathBuf,
        pub package_root: PathBuf,
    }

    struct Candidate {
        handle: Handle,
        name: String,
    }

    unsafe extern "system" fn collect(
        ep: Handle,
        info: *const EpInfo,
        context: *mut c_void,
    ) -> i32 {
        // SAFETY: the catalog passes a valid info for the call's duration and
        // the context is the Vec `find_migraphx` handed it.
        unsafe {
            let candidates = &mut *(context as *mut Vec<Candidate>);
            if let Some(info) = info.as_ref()
                && !info.name.is_null()
                && info.certification == CERTIFIED
            {
                let name = CStr::from_ptr(info.name).to_string_lossy().into_owned();
                if name.contains("MIGraphX") {
                    candidates.push(Candidate { handle: ep, name });
                }
            }
        }
        1
    }

    fn read_path(ep: Handle, size: PathSize, read: PathRead) -> Result<PathBuf, String> {
        let mut length = 0usize;
        // SAFETY: the functions are the catalog's, the handle one it gave.
        let hr = unsafe { size(ep, &mut length) };
        if hr < 0 || length == 0 {
            return Err(format!("the catalog returned no path ({hr:#x})"));
        }
        let mut buffer = vec![0 as c_char; length];
        // SAFETY: as above; `buffer` holds `length` bytes.
        let hr = unsafe { read(ep, length, buffer.as_mut_ptr(), std::ptr::null_mut()) };
        if hr < 0 {
            return Err(format!("the catalog failed to give a path ({hr:#x})"));
        }
        // SAFETY: the catalog writes a NUL-terminated UTF-8 string.
        let text = unsafe { CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        Ok(PathBuf::from(text))
    }

    /// What `GetProcAddress` hands back, before it is cast to the symbol's
    /// declared signature.
    type FarProc = unsafe extern "system" fn() -> isize;

    pub fn find_migraphx(dll: &Path) -> Result<Found, String> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated wide path.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return Err(format!("load {}", dll.display()));
        }
        let symbol = |name: &CStr| {
            // SAFETY: `module` is loaded; the name is NUL-terminated.
            unsafe { GetProcAddress(module, name.as_ptr().cast()) }
                .ok_or_else(|| format!("{} lacks {}", dll.display(), name.to_string_lossy()))
        };
        let result = (|| {
            // SAFETY: each symbol has the signature `WinMLEpCatalog.h` declares.
            let (create, release, enumerate, ensure, lib_size, lib_read, root_size, root_read) = unsafe {
                (
                    std::mem::transmute::<FarProc, CatalogCreate>(symbol(c"WinMLEpCatalogCreate")?),
                    std::mem::transmute::<FarProc, CatalogRelease>(symbol(
                        c"WinMLEpCatalogRelease",
                    )?),
                    std::mem::transmute::<FarProc, CatalogEnum>(symbol(
                        c"WinMLEpCatalogEnumProviders",
                    )?),
                    std::mem::transmute::<FarProc, EnsureReady>(symbol(c"WinMLEpEnsureReady")?),
                    std::mem::transmute::<FarProc, PathSize>(symbol(c"WinMLEpGetLibraryPathSize")?),
                    std::mem::transmute::<FarProc, PathRead>(symbol(c"WinMLEpGetLibraryPath")?),
                    std::mem::transmute::<FarProc, PathSize>(symbol(
                        c"WinMLEpGetPackageRootPathSize",
                    )?),
                    std::mem::transmute::<FarProc, PathRead>(symbol(c"WinMLEpGetPackageRootPath")?),
                )
            };
            let mut catalog: Handle = std::ptr::null_mut();
            // SAFETY: the catalog's own functions on the handle it creates.
            let hr = unsafe { create(&mut catalog) };
            if hr < 0 {
                return Err(format!("create the Windows ML catalog ({hr:#x})"));
            }
            let mut candidates: Vec<Candidate> = Vec::new();
            let found = (|| {
                // SAFETY: `collect` matches the callback type; the context
                // outlives the call.
                let hr = unsafe {
                    enumerate(
                        catalog,
                        collect,
                        (&mut candidates as *mut Vec<Candidate>).cast(),
                    )
                };
                if hr < 0 {
                    return Err(format!("list the Windows ML providers ({hr:#x})"));
                }
                let candidate = candidates
                    .first()
                    .ok_or("Windows ML offers no certified MIGraphX plugin for this machine")?;
                // SAFETY: a handle the enumeration gave, its catalog alive.
                let hr = unsafe { ensure(candidate.handle) };
                if hr < 0 {
                    return Err(format!("download the MIGraphX plugin ({hr:#x})"));
                }
                Ok(Found {
                    name: candidate.name.clone(),
                    library: read_path(candidate.handle, lib_size, lib_read)?,
                    package_root: read_path(candidate.handle, root_size, root_read)?,
                })
            })();
            // SAFETY: the handle `create` returned.
            unsafe { release(catalog) };
            found
        })();
        // SAFETY: the module loaded above; nothing of it is used after.
        unsafe { FreeLibrary(module) };
        result
    }
}
