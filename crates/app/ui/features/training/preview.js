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

import { elements } from '../../core/dom.js';
import { notify, state, TRAINING_PREVIEW_ENABLED } from '../../core/state.js';
import { escapeHtml } from '../../shared/html.js';
import { basename } from '../../shared/path.js';
import { loadPhotoPreviews, PreviewPurpose } from '../../shared/previews.js';
import { setFooterStatus } from '../../shared/status.js';
import { formatMinutesSeconds } from '../../shared/utils.js';

export function createTrainingPreviewController() {
  function setTrainingPhaseBadge(phase) {
    if (!elements.trainPhaseBadge) return;

    const isDeep = phase === 'deep' || phase === 'fit';
    elements.trainPhaseBadge.textContent = phase === 'fit' ? 'Fitting Model' : isDeep ? 'Deep Pass' : 'Fast Pass';
    elements.trainPhaseBadge.classList.toggle('deep', isDeep);
    elements.trainPhaseBadge.classList.toggle('fast', !isDeep);
  }

  function setTrainingStreamEmpty(message) {
    if (!elements.trainStreamEmpty) return;

    elements.trainStreamEmpty.textContent = message;
    elements.trainStreamEmpty.classList.toggle('hidden', state.trainingStreamPaths.length > 0);
  }

  function pushTrainingConsoleLine(message) {
    if (!elements.trainConsole || !message || message === state.lastTrainingConsoleMessage) {
      return;
    }

    state.lastTrainingConsoleMessage = message;
    const lines = Array.from(elements.trainConsole.querySelectorAll('.console-line'))
      .map((node) => node.textContent || '')
      .filter(Boolean);

    lines.push(`> ${message}`);
    const trimmed = lines.slice(-4);
    elements.trainConsole.innerHTML = trimmed
      .map((line) => `<span class="console-line">${escapeHtml(line)}</span>`)
      .join('');
  }

  function appendTrainingStreamThumb(preview, rawPath) {
    if (!preview?.url || !rawPath) {
      return;
    }

    if (state.trainingStreamPaths.includes(rawPath)) {
      return;
    }

    state.trainingStreamPaths.push(rawPath);

    if (elements.trainImageStream) {
      const thumb = document.createElement('div');
      thumb.className = 'stream-thumb analyzed';
      thumb.dataset.rawPath = rawPath;
      thumb.title = basename(rawPath);
      thumb.style.backgroundImage = `url("${preview.url}")`;
      const overlay = elements.trainImageStream.querySelector('.stream-overlay');
      elements.trainImageStream.insertBefore(thumb, overlay || null);
    }

    while (state.trainingStreamPaths.length > 16) {
      state.trainingStreamPaths.shift();
      elements.trainImageStream?.querySelector('.stream-thumb')?.remove();
    }

    state.trainingStreamThumbs.push({ ...preview, path: rawPath });
    while (state.trainingStreamThumbs.length > 16) {
      state.trainingStreamThumbs.shift();
    }
    notify();
    window.dispatchEvent(new CustomEvent('redlnx:train-stream'));

    setTrainingStreamEmpty('');
  }

  function resetTrainingPreview(
    message = TRAINING_PREVIEW_ENABLED
      ? 'Profiling started. Waiting for first RAW preview...'
      : 'Live preview disabled for speed'
  ) {
    state.trainingPreviewRequestId += 1;
    state.lastTrainingPreviewPath = null;
    state.lastTrainingPreviewUpdateAt = 0;
    state.trainingStreamPaths = [];
    state.trainingStreamThumbs = [];
    state.lastTrainingConsoleMessage = null;
    window.dispatchEvent(new CustomEvent('redlnx:train-stream'));

    elements.trainImageStream?.querySelectorAll('.stream-thumb').forEach((node) => node.remove());
    setTrainingStreamEmpty(message);

    if (elements.trainConsole) {
      elements.trainConsole.innerHTML = `
        <span class="console-line">&gt; [SYS] Profiling runtime ready</span>
        <span class="console-line">&gt; ${escapeHtml(message)}</span>
      `;
    }

    if (elements.trainPercent) {
      elements.trainPercent.textContent = '0%';
    }
    if (elements.trainParsedCount) {
      elements.trainParsedCount.innerHTML = '0 <span style="font-size:0.8rem; color:var(--text-muted);" id="train-total-count">/ 0</span>';
      elements.trainTotalCount = document.getElementById('train-total-count');
    }
    if (elements.trainClusters) {
      elements.trainClusters.textContent = '--';
    }
    if (elements.trainEtaHealth) {
      elements.trainEtaHealth.textContent = '--';
    }
  }

  async function maybeUpdateTrainingPreview(rawPath, phase) {
    if (!TRAINING_PREVIEW_ENABLED) {
      return;
    }

    if (!rawPath) {
      const waitingMessage = phase === 'deep'
        ? 'Deep pass running. Waiting for next RAW preview...'
        : 'Fast pass running. Waiting for first RAW path...';
      setTrainingStreamEmpty(waitingMessage);
      return;
    }

    if (rawPath === state.lastTrainingPreviewPath) {
      return;
    }

    // A photo the stream already shows keeps its preview: loading it again
    // revokes the object URL its tile displays.
    if (state.trainingStreamPaths.includes(rawPath)) {
      return;
    }

    const now = Date.now();
    if (now - state.lastTrainingPreviewUpdateAt < 900) {
      return;
    }

    state.lastTrainingPreviewPath = rawPath;
    state.lastTrainingPreviewUpdateAt = now;
    const requestId = ++state.trainingPreviewRequestId;

    const rows = await loadPhotoPreviews([rawPath], PreviewPurpose.Suggestion, true);

    if (requestId !== state.trainingPreviewRequestId) {
      return;
    }

    const thumb = Array.isArray(rows) ? rows[0] : null;
    if (thumb?.url) {
      appendTrainingStreamThumb(thumb, rawPath);
      return;
    }

    setTrainingStreamEmpty(`Preview unavailable for ${basename(rawPath)}`);
  }

  function updateProfilingProgressUI(progress, profilingStart) {
    const processed = progress.processed || 0;
    const total = progress.total || 0;
    const successful = progress.successful || 0;
    const failed = progress.failed || 0;
    const percentage = Number(progress.percentage || 0);
    const phase = normalizeProfilingPhase(progress.phase, progress.current_file);
    const step = normalizeProfilingStep(progress.step);
    const stepElapsedSeconds = Number(progress.step_elapsed_seconds || 0);
    const rawPath = typeof progress.current_raw_path === 'string' && progress.current_raw_path.trim()
      ? progress.current_raw_path
      : null;
    const label = normalizeProfilingLabel(progress.current_file)
      || (rawPath ? basename(rawPath) : phase === 'fit' ? 'Fitting model...' : 'Scanning records...');
    const activityLabel = formatTrainingActivity({
      phase,
      step,
      stepElapsedSeconds,
      label,
      rawPath
    });

    setTrainingPhaseBadge(phase);
    if (elements.trainCurrentFile) {
      elements.trainCurrentFile.textContent = activityLabel;
      elements.trainCurrentFile.title = rawPath || label;
    }
    if (TRAINING_PREVIEW_ENABLED) {
      maybeUpdateTrainingPreview(rawPath, phase).catch((error) => {
        console.debug('Training preview refresh failed:', error);
      });
    }

    pushTrainingConsoleLine(`[${phase.toUpperCase()}] ${formatConsoleActivity(step, stepElapsedSeconds, rawPath ? basename(rawPath) : label)}`);

    const successRate = processed > 0 ? (successful / processed) * 100 : 0;
    const elapsedSeconds = Math.floor((Date.now() - profilingStart) / 1000);
    let etaLabel = '--:--';

    if (processed > 0 && total > processed) {
      const etaSeconds = Math.floor((elapsedSeconds / processed) * (total - processed));
      etaLabel = formatMinutesSeconds(etaSeconds);
    } else if (processed >= total && total > 0) {
      etaLabel = '00:00';
    }

    if (elements.trainPercent) {
      const roundedPercent = total > 0 ? Math.round(percentage || (processed / total) * 100) : 0;
      elements.trainPercent.textContent = `${roundedPercent}%`;
    }
    if (elements.trainParsedCount) {
      elements.trainParsedCount.innerHTML = `${processed} <span style="font-size:0.8rem; color:var(--text-muted);" id="train-total-count">/ ${total}</span>`;
      elements.trainTotalCount = document.getElementById('train-total-count');
    }
    if (elements.trainClusters) {
      elements.trainClusters.textContent = String(successful);
    }
    if (elements.trainEtaHealth) {
      const summary = phase === 'fit'
        ? `${successRate.toFixed(0)}% ok, fitting model, ${failed} fail`
        : processed === 0
          ? `${phase === 'deep' ? 'Deep' : 'Fast'} pass`
          : `${successRate.toFixed(0)}% ok, ETA ${etaLabel}, ${failed} fail${phase === 'deep' && step ? `, ${humanizeProfilingStep(step)} ${stepElapsedSeconds}s` : ''}`;
      elements.trainEtaHealth.textContent = summary;
    }

    const roundedPercent = total > 0 ? Math.round(percentage || (processed / total) * 100) : 0;
    if (state.isTrainingPaused) {
      setFooterStatus(`Training paused at ${roundedPercent}%`, 'warning');
    } else {
      setFooterStatus(`Training ${roundedPercent}%`, 'working');
    }
  }

  return {
    resetTrainingPreview,
    setTrainingPhaseBadge,
    updateProfilingProgressUI
  };
}

function normalizeProfilingStep(step) {
  const value = String(step || '').trim().toLowerCase();
  return value || '';
}

function humanizeProfilingStep(step) {
  switch (step) {
    case 'scan_xmp':
      return 'scanning XMPs';
    case 'parse_xmp':
      return 'parsing XMPs';
    case 'prepare_samples':
      return 'preparing deep samples';
    case 'load_raw':
      return 'loading RAW';
    case 'extract_features':
      return 'extracting features';
    case 'extract_exif':
      return 'reading EXIF';
    case 'scene_classify':
      return 'classifying scene';
    case 'deep_complete':
      return 'finalizing deep pass';
    case 'fit_model':
      return 'fitting model';
    default:
      return step.replace(/_/g, ' ');
  }
}

function formatTrainingActivity({ phase, step, stepElapsedSeconds, label, rawPath }) {
  if (phase !== 'deep' || !step) {
    return label;
  }

  const subject = rawPath ? basename(rawPath) : label;
  const stepLabel = humanizeProfilingStep(step);
  if (stepElapsedSeconds > 2) {
    return `${subject}, ${stepLabel}, ${stepElapsedSeconds}s`;
  }
  return `${subject}, ${stepLabel}`;
}

function formatConsoleActivity(step, stepElapsedSeconds, subject) {
  if (!step) {
    return subject;
  }

  const stepLabel = humanizeProfilingStep(step);
  return stepElapsedSeconds > 2
    ? `${stepLabel} ${stepElapsedSeconds}s, ${subject}`
    : `${stepLabel}, ${subject}`;
}

function normalizeProfilingPhase(phase, currentFile) {
  const value = String(phase || '').toLowerCase();
  if (value === 'fast' || value === 'deep' || value === 'fit') {
    return value;
  }

  const label = String(currentFile || '').toLowerCase();
  if (label.startsWith('deep:')) {
    return 'deep';
  }
  return 'fast';
}

function normalizeProfilingLabel(currentFile) {
  if (!currentFile) {
    return '';
  }
  return String(currentFile)
    .replace(/^fast:/i, '')
    .replace(/^deep:/i, '')
    .trim();
}
