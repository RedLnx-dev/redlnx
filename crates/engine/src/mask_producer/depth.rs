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

// SPDX-License-Identifier: AGPL-3.0-only

use super::ProducedDepthMap;
use crate::mask_orientation::{to_sensor_frame, upright_rgb};
use crate::raster_store::{RasterId, RasterStore};
use redlnx_ml::DepthAnythingEstimator;

/// Produce one normalized relative-depth map per corrected preview base.
/// Repeated range-mask requests resolve the base-key binding and skip inference.
pub fn produce_depth_map(
    estimator: &DepthAnythingEstimator,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    store: &RasterStore,
) -> Result<ProducedDepthMap, String> {
    use redlnx_render::operators::masks_semantic::SemanticMaskKind;

    produce_depth_map_with_commit(
        estimator,
        rgb,
        width,
        height,
        orientation,
        store,
        |depth_ref, raster| {
            store.bind_mask(depth_ref, raster.clone());
            store.bind_kind(SemanticMaskKind::Depth, raster.clone());
            Ok(())
        },
    )
}

/// Publish a computed depth only while the caller's edit generation is still
/// current. The callback owns both exact-ref and kind binding on cache hits
/// and new inference, so a stale worker cannot rebind either one.
pub fn produce_depth_map_with_commit(
    estimator: &DepthAnythingEstimator,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    store: &RasterStore,
    commit: impl FnOnce(&str, &RasterId) -> Result<(), String>,
) -> Result<ProducedDepthMap, String> {
    // Cache lookup and publication form one transaction across concurrent range requests.
    let _production = store
        .depth_producer_gate
        .lock()
        .map_err(|_| "depth producer lock poisoned")?;

    let depth_ref = format!(
        "{}-{}",
        depth_source_ref(rgb, width, height)?,
        estimator.max_dimension()
    );
    if let Some((raster, entry)) = store.bound_mask_entry(&depth_ref) {
        commit(&depth_ref, &raster)?;
        return Ok(ProducedDepthMap {
            depth_ref,
            raster,
            raster_width: entry.width,
            raster_height: entry.height,
            cached: true,
            inference_ms: 0,
            upload_ms: 0,
        });
    }

    let inference_started = std::time::Instant::now();
    let upright = upright_rgb(rgb, width, height, orientation);
    let mut depth = estimator
        .predict_relative_depth(&upright.bytes, upright.width, upright.height)
        .map_err(|error| format!("Depth-Anything inference failed: {error}"))?;
    drop(upright);
    to_sensor_frame(
        &mut depth.weights,
        &mut depth.width,
        &mut depth.height,
        orientation,
    );
    let inference_ms = inference_started.elapsed().as_millis() as u64;
    if estimator.execution_provider() == "CPU" {
        tracing::warn!("Depth-Anything is using the CPU fallback; depth preparation may be slower");
    }
    let upload_started = std::time::Instant::now();
    let raster = store.upload(
        depth.width,
        depth.height,
        crate::mask_asset::quantize_u16(depth.weights),
    );
    commit(&depth_ref, &raster)?;
    let upload_ms = upload_started.elapsed().as_millis() as u64;
    Ok(ProducedDepthMap {
        depth_ref,
        raster,
        raster_width: depth.width,
        raster_height: depth.height,
        cached: false,
        inference_ms,
        upload_ms,
    })
}

fn depth_source_ref(rgb: &[u8], width: u32, height: u32) -> Result<String, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| "depth source dimensions overflow".to_string())?;
    if width == 0 || height == 0 || rgb.len() != expected {
        return Err(format!(
            "depth source buffer mismatch: {} bytes for {width}x{height}",
            rgb.len()
        ));
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"redlnx-depth-base-v1");
    hasher.update(&width.to_le_bytes());
    hasher.update(&height.to_le_bytes());
    hasher.update(rgb);
    Ok(hasher.finalize().to_hex().to_string())
}
