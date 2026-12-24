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

use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::{Deserialize, Serialize};

use crate::pipeline::LinearImage;

const FRAME_MAGIC: &[u8; 8] = b"RLNXNR01";
const FRAME_HEADER_BYTES: usize =
    FRAME_MAGIC.len() + 2 * std::mem::size_of::<u32>() + 12 * std::mem::size_of::<f32>();
const PIXELS_PER_IO_CHUNK: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRequest {
    pub input: PathBuf,
    pub output: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkerProgress {
    pub done: usize,
    pub total: usize,
}

pub fn write_frame(
    path: &Path,
    image: &LinearImage,
    cam_to_xyz: [[f32; 4]; 3],
) -> Result<(), String> {
    let expected = image.width as usize * image.height as usize;
    if image.pixels.len() != expected {
        return Err(format!(
            "linear frame length mismatch: {} != {expected}",
            image.pixels.len()
        ));
    }
    let file = std::fs::File::create(path)
        .map_err(|error| format!("create {}: {error}", path.display()))?;
    let mut writer = BufWriter::new(file);
    writer
        .write_all(FRAME_MAGIC)
        .and_then(|_| writer.write_all(&image.width.to_le_bytes()))
        .and_then(|_| writer.write_all(&image.height.to_le_bytes()))
        .map_err(|error| format!("write {} header: {error}", path.display()))?;
    for row in cam_to_xyz {
        for value in row {
            writer
                .write_all(&value.to_le_bytes())
                .map_err(|error| format!("write {} matrix: {error}", path.display()))?;
        }
    }
    let mut bytes = Vec::with_capacity(PIXELS_PER_IO_CHUNK * 3 * std::mem::size_of::<f32>());
    for pixels in image.pixels.chunks(PIXELS_PER_IO_CHUNK) {
        bytes.clear();
        for pixel in pixels {
            for value in pixel {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        writer
            .write_all(&bytes)
            .map_err(|error| format!("write {} pixels: {error}", path.display()))?;
    }
    writer
        .flush()
        .map_err(|error| format!("flush {}: {error}", path.display()))
}

pub fn read_frame(path: &Path) -> Result<(LinearImage, [[f32; 4]; 3]), String> {
    let file =
        std::fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    let file_len = file
        .metadata()
        .map_err(|error| format!("stat {}: {error}", path.display()))?
        .len();
    let mut reader = BufReader::new(file);
    let mut magic = [0u8; 8];
    reader
        .read_exact(&mut magic)
        .map_err(|error| format!("read {} magic: {error}", path.display()))?;
    if &magic != FRAME_MAGIC {
        return Err(format!("invalid linear frame magic in {}", path.display()));
    }
    let width = read_u32(&mut reader, path)?;
    let height = read_u32(&mut reader, path)?;
    let count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| format!("linear frame dimensions overflow: {width}x{height}"))?;
    let payload_bytes = count
        .checked_mul(3 * std::mem::size_of::<f32>())
        .ok_or_else(|| format!("linear frame payload overflow: {width}x{height}"))?;
    let expected_len = FRAME_HEADER_BYTES
        .checked_add(payload_bytes)
        .ok_or_else(|| format!("linear frame size overflow: {width}x{height}"))?;
    let expected_len = u64::try_from(expected_len)
        .map_err(|_| format!("linear frame size is not representable: {width}x{height}"))?;
    if file_len != expected_len {
        return Err(format!(
            "linear frame size mismatch in {}: {file_len} != {expected_len}",
            path.display()
        ));
    }
    let mut cam_to_xyz = [[0.0f32; 4]; 3];
    for row in &mut cam_to_xyz {
        for value in row {
            *value = read_f32(&mut reader, path)?;
        }
    }
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(count)
        .map_err(|error| format!("reserve {} pixels: {error}", path.display()))?;
    let mut bytes = vec![0u8; PIXELS_PER_IO_CHUNK * 3 * std::mem::size_of::<f32>()];
    while pixels.len() < count {
        let chunk_pixels = (count - pixels.len()).min(PIXELS_PER_IO_CHUNK);
        let chunk_bytes = chunk_pixels * 3 * std::mem::size_of::<f32>();
        reader
            .read_exact(&mut bytes[..chunk_bytes])
            .map_err(|error| format!("read {} pixels: {error}", path.display()))?;
        for pixel in bytes[..chunk_bytes]
            .as_chunks::<{ 3 * std::mem::size_of::<f32>() }>()
            .0
        {
            pixels.push([
                f32::from_le_bytes(pixel[0..4].try_into().expect("four bytes")),
                f32::from_le_bytes(pixel[4..8].try_into().expect("four bytes")),
                f32::from_le_bytes(pixel[8..12].try_into().expect("four bytes")),
            ]);
        }
    }
    let mut trailing = [0u8; 1];
    if reader
        .read(&mut trailing)
        .map_err(|error| format!("read {} tail: {error}", path.display()))?
        != 0
    {
        return Err(format!("trailing bytes in linear frame {}", path.display()));
    }
    Ok((
        LinearImage {
            width,
            height,
            pixels,
        },
        cam_to_xyz,
    ))
}

fn read_u32(reader: &mut impl Read, path: &Path) -> Result<u32, String> {
    let mut bytes = [0u8; 4];
    reader
        .read_exact(&mut bytes)
        .map_err(|error| format!("read {} header: {error}", path.display()))?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_f32(reader: &mut impl Read, path: &Path) -> Result<f32, String> {
    let mut bytes = [0u8; 4];
    reader
        .read_exact(&mut bytes)
        .map_err(|error| format!("read {} payload: {error}", path.display()))?;
    Ok(f32::from_le_bytes(bytes))
}

struct WorkerOptions {
    plan: crate::nr_execution::NrExecutionPlan,
    total: usize,
    cpu_threads: usize,
}

enum WorkerFailure {
    Usage(String),
    Io(String),
    Inference(String),
}

impl WorkerFailure {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Inference(_) => 2,
            Self::Usage(_) | Self::Io(_) => 1,
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Usage(message) | Self::Io(message) | Self::Inference(message) => message,
        }
    }
}

pub fn run(args: impl IntoIterator<Item = String>) -> ExitCode {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .try_init();
    struct OrtShutdown;
    impl Drop for OrtShutdown {
        fn drop(&mut self) {
            redlnx_ml::runtime::begin_ort_shutdown();
        }
    }
    let _shutdown = OrtShutdown;
    match parse_options(args).and_then(|options| {
        #[cfg(feature = "gpu")]
        open_render_adapter(options.plan.adapter.backend);
        redlnx_ml::with_cpu_thread_limit(options.cpu_threads, || run_worker(options))
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("nr-worker: {}", error.message());
            ExitCode::from(error.exit_code())
        }
    }
}

/// Open the render context as the app did, off-thread so a slow adapter
/// enumeration never delays the first frame. A plan on DX12 opens nothing
/// else and a plan without an adapter opens nothing: Vulkan may be what the
/// app's process had to avoid.
#[cfg(feature = "gpu")]
fn open_render_adapter(backend: crate::nr_execution::ShaderBackend) {
    use crate::nr_execution::ShaderBackend;
    std::thread::spawn(move || {
        let pinned = match backend {
            ShaderBackend::Unavailable => Err("the plan names no render adapter".to_string()),
            ShaderBackend::Dx12 => crate::gpu::context::pin_backends("dx12"),
            ShaderBackend::Vulkan | ShaderBackend::Metal => Ok(()),
        };
        match pinned {
            Ok(()) => tracing::info!(
                target: "redlnx_render::nr_worker",
                "{}",
                crate::gpu::probe::adapter_limits_report("nr-worker standalone")
            ),
            Err(reason) => tracing::warn!(
                target: "redlnx_render::nr_worker",
                "gpu context not opened: {reason}"
            ),
        }
    });
}

fn parse_options(args: impl IntoIterator<Item = String>) -> Result<WorkerOptions, WorkerFailure> {
    let mut args = args.into_iter();
    let mut plan = None;
    let mut total = 0usize;
    let mut serve = false;
    let mut cpu_threads = redlnx_ml::physical_cpu_threads();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--plan-json" => {
                let value = args
                    .next()
                    .ok_or_else(|| WorkerFailure::Usage("--plan-json needs a value".to_string()))?;
                plan = Some(serde_json::from_str(&value).map_err(|error| {
                    WorkerFailure::Usage(format!("invalid --plan-json: {error}"))
                })?);
            }
            "--total" => total = parse_usize(args.next(), "--total")?,
            "--cpu-threads" => {
                cpu_threads = parse_usize(args.next(), "--cpu-threads")?;
                if cpu_threads == 0 {
                    return Err(WorkerFailure::Usage(
                        "--cpu-threads must be positive".to_string(),
                    ));
                }
            }
            "--serve" => serve = true,
            _ => return Err(WorkerFailure::Usage(format!("unknown argument: {arg}"))),
        }
    }
    let plan = plan.ok_or_else(|| WorkerFailure::Usage("--plan-json is required".to_string()))?;
    if !serve {
        return Err(WorkerFailure::Usage("--serve is required".to_string()));
    }
    Ok(WorkerOptions {
        plan,
        total,
        cpu_threads,
    })
}

fn parse_usize(value: Option<String>, flag: &str) -> Result<usize, WorkerFailure> {
    value
        .ok_or_else(|| WorkerFailure::Usage(format!("{flag} needs a value")))?
        .parse()
        .map_err(|_| WorkerFailure::Usage(format!("invalid integer for {flag}")))
}

fn run_worker(options: WorkerOptions) -> Result<(), WorkerFailure> {
    let stdin = std::io::stdin();
    let mut done = 0usize;
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| WorkerFailure::Io(format!("stdin: {error}")))?;
        if line.trim().is_empty() {
            continue;
        }
        let request: WorkerRequest = serde_json::from_str(&line)
            .map_err(|error| WorkerFailure::Io(format!("request JSON: {error}")))?;
        process_request(&request, &options)?;
        done += 1;
        emit_progress(done, options.total)?;
    }
    Ok(())
}

fn process_request(request: &WorkerRequest, options: &WorkerOptions) -> Result<(), WorkerFailure> {
    let (mut image, cam_to_xyz) = read_frame(&request.input).map_err(WorkerFailure::Io)?;
    let model =
        options.plan.models.linear.as_deref().ok_or_else(|| {
            WorkerFailure::Inference("linear NR model is unavailable".to_string())
        })?;
    crate::operators::ai_denoise::run_with_provider_policy(
        &mut image,
        cam_to_xyz,
        model,
        options.plan.tile,
        options.plan.overlap,
        &options.plan,
    )
    .map_err(WorkerFailure::Inference)?;
    write_frame(&request.output, &image, cam_to_xyz).map_err(WorkerFailure::Io)
}

fn emit_progress(done: usize, total: usize) -> Result<(), WorkerFailure> {
    let line = serde_json::to_string(&WorkerProgress { done, total })
        .map_err(|error| WorkerFailure::Io(format!("progress JSON: {error}")))?;
    println!("{line}");
    std::io::stdout()
        .flush()
        .map_err(|error| WorkerFailure::Io(format!("stdout: {error}")))
}
