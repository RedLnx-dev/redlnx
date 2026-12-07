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

use std::path::PathBuf;

use rayon::prelude::*;
use redlnx_core::previews::{PreviewPixels, PreviewPurpose, PreviewSource, resolve};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PhotoPreviewPurpose {
    Grid,
    Import,
    Suggestion,
    Cull,
    Viewer,
}

impl From<PhotoPreviewPurpose> for PreviewPurpose {
    fn from(value: PhotoPreviewPurpose) -> Self {
        match value {
            PhotoPreviewPurpose::Grid => Self::Grid,
            PhotoPreviewPurpose::Import => Self::Import,
            PhotoPreviewPurpose::Suggestion => Self::Suggestion,
            PhotoPreviewPurpose::Cull => Self::Cull,
            PhotoPreviewPurpose::Viewer => Self::Viewer {
                max_dim: crate::tauri_commands::library_previews::configured_large_target(),
            },
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPreview {
    path: String,
    bytes: Option<Vec<u8>>,
    mime_type: Option<&'static str>,
    error: Option<String>,
}

#[tauri::command]
pub async fn load_photo_previews(
    photos: Vec<String>,
    purpose: PhotoPreviewPurpose,
) -> Result<Vec<PhotoPreview>, String> {
    // The decodes run in the Governor's share, not on the global pool where the
    // open photo's render operators run.
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::DevelopPreview)
        .await;
    tauri::async_runtime::spawn_blocking(move || {
        let pool =
            redlnx_app::job_runner::build_worker_pool("photo-previews", quota.decode_workers)?;
        let _quota = quota;
        Ok::<_, String>(pool.install(|| {
            photos
                .into_par_iter()
                .map(|path| load_photo_preview(path, purpose.into()))
                .collect::<Vec<_>>()
        }))
    })
    .await
    .map_err(|error| format!("Preview task failed: {error}"))?
}

fn load_photo_preview(path: String, purpose: PreviewPurpose) -> PhotoPreview {
    let source_path = PathBuf::from(&path);
    let result = resolve(PreviewSource::new(&source_path), purpose)
        .map_err(|error| error.to_string())
        .and_then(|pixels| match pixels {
            PreviewPixels::Encoded { bytes, .. } => Ok((bytes, "image/webp")),
            PreviewPixels::DynamicImage(image) => {
                let rgb = image.into_rgb8();
                let bytes = redlnx_core::preview_jpeg::encode_rgb8(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    85,
                )
                .map_err(|error| format!("preview encode failed: {error}"))?;
                Ok((bytes, "image/jpeg"))
            }
        });

    match result {
        Ok((bytes, mime_type)) => PhotoPreview {
            path,
            bytes: Some(bytes),
            mime_type: Some(mime_type),
            error: None,
        },
        Err(error) => PhotoPreview {
            path,
            bytes: None,
            mime_type: None,
            error: Some(error.to_string()),
        },
    }
}
