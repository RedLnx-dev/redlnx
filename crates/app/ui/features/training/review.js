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

import { state } from '../../core/state.js';
import { escapeHtml } from '../../shared/html.js';
import { formatMinutesSeconds } from '../../shared/utils.js';

export async function completeTrainingReview({ genreIconMarkup, renderToneBars, updateActiveStyleCard }, result) {
  const preview = result.adjustment_preview || {};
  const processingSeconds = Math.round(result.processing_time_seconds || 0);
  const confidence = Math.round(result.confidence || 0);

  const tags = result.tags || [];
  const confidenceColor = confidence < 50 ? 'var(--error)' : confidence < 70 ? 'var(--warning)' : 'var(--success)';
  const confidenceBg = `conic-gradient(${confidenceColor} ${confidence}%, var(--bg-input) ${confidence}%)`;

  const reviewHero = document.getElementById('review-hero');
  if (reviewHero) reviewHero.innerHTML = `
    <div class="review-hero-top">
      <div class="review-hero-identity">
        <span class="review-hero-icon">${genreIconMarkup(result.detected_genre)}</span>
        <div>
          <div class="review-hero-name">${escapeHtml(result.style_name || result.detected_genre)}</div>
          <div class="review-hero-meta">${escapeHtml(result.detected_genre)} &middot; ${result.parsed_xmp_files} photos${result.collection_variant_count ? ` &middot; ${result.collection_variant_count} sub-styles` : ''}</div>
        </div>
      </div>
      <div class="confidence-ring" style="background: ${confidenceBg};" title="Confidence: ${confidence}%">${confidence}%</div>
    </div>
    <div class="review-tags">${tags.map((tag) => `<span class="style-tag">${escapeHtml(tag)}</span>`).join('')}</div>
  `;

  renderToneBars(document.getElementById('review-tone'), preview);
  hideTrainingCoverCandidates();

  const finalStats = document.getElementById('final-training-stats');
  if (finalStats) finalStats.innerHTML = `
    <div class="final-stat"><span class="stat-name">Parsed:</span><span class="stat-value">${result.parsed_xmp_files}/${result.total_xmp_files}</span></div>
    <div class="final-stat"><span class="stat-name">Health:</span><span class="stat-value">${Number(result.training_health_score || 0).toFixed(0)}/100</span></div>
    <div class="final-stat"><span class="stat-name">Deep Samples:</span><span class="stat-value">${result.deep_successful || 0} ok / ${result.deep_failed || 0} fail</span></div>
    <div class="final-stat"><span class="stat-name">EXIF Coverage:</span><span class="stat-value">${Number(result.deep_exif_any_coverage_pct || 0).toFixed(0)}%</span></div>
    <div class="final-stat"><span class="stat-name">Mode:</span><span class="stat-value">${result.training_mode || 'fast+deep'}</span></div>
    <div class="final-stat"><span class="stat-name">Time:</span><span class="stat-value">${formatMinutesSeconds(processingSeconds)}</span></div>
    <div class="final-stat"><span class="stat-name">Model:</span><span class="stat-value">${result.model_exists ? 'ONNX ready' : 'Adaptive only'}</span></div>
    <div class="final-stat"><span class="stat-name">Masks:</span><span class="stat-value">${Number(result.mask_usage_rate || 0).toFixed(0)}% (${result.records_with_any_masks || 0})</span></div>
    <div class="final-stat"><span class="stat-name">Behavior:</span><span class="stat-value">${String(result.style_behavior || 'global_first').replace(/_/g, ' ')}</span></div>
    <div class="final-stat"><span class="stat-name">Skipped AI:</span><span class="stat-value">${result.skipped_ai_sources || 0}</span></div>
    <div class="final-stat"><span class="stat-name">Skipped Dup:</span><span class="stat-value">${result.skipped_duplicate_sources || 0}</span></div>
  `;

  if (result.style_id) {
    state.selectedStyleId = result.style_id;
    updateActiveStyleCard?.();
  }
}

function hideTrainingCoverCandidates() {
  const container = document.getElementById('review-preview-candidates');
  if (!container) return;
  container.classList.add('hidden');
  container.innerHTML = '';
}
