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

import { manualEdit } from './store-bridge.js';
import { requestAutoCrop } from './auto-crop-bridge.js';
import { autoCropState } from './auto-crop-state.svelte.js';
import { cropRectForAspect, levelTransform, resolveCrop } from './crop-apply.js';
import { planEntryOutcome } from './develop-style.js';
import { invertForAuto, isInverted, isScan } from './film-negative.svelte.js';
import { t } from './i18n.js';
import {
  autoDevelop,
  autoWhiteBalance,
  planSmartForPhotos,
  recordAutoDevelop,
  recordStylePrediction,
  setActiveLookPack,
} from '../../features/manual-edit/api.js';
import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
import { showToast } from '../../shared/toast.js';

const AUTO_WB_MODE_KEY = 'redlnx.manualEdit.autoWbMode';
const CAPTURE_FIELDS = ['iso', 'focal_length', 'aperture', 'exposure_time', 'flash_used'];
const WHITE_LEVERS = new Set(['temperature', 'tint']);

function stripLevers(writes, keys) {
  return (writes || [])
    .map((write) => {
      const levers = Object.fromEntries(Object.entries(write.levers || {}).filter(([k]) => !keys.has(k)));
      return Object.keys(levers).length ? { ...write, levers } : null;
    })
    .filter(Boolean);
}

function withWhiteRecord(record, wbRecord) {
  const wbWrite = wbRecord?.writes?.at(-1);
  if (!wbWrite) return record;
  return { writes: [...stripLevers(record?.writes, WHITE_LEVERS), wbWrite] };
}

// The develop with the wand's white and the record of it.
function withWhite(adjustments, wbResult) {
  if (!wbResult?.solution) return adjustments;
  const { temperature, tint } = wbResult.solution;
  return { ...adjustments, temperature, tint, ...(wbResult.record ? { record: wbResult.record } : {}) };
}

function readAutoWbMode() {
  try {
    return localStorage.getItem(AUTO_WB_MODE_KEY) === 'pro' ? 'pro' : 'auto';
  } catch (_) {
    return 'auto';
  }
}

function withCapture(adjustments, base) {
  const filled = { ...adjustments };
  for (const field of CAPTURE_FIELDS) filled[field] ??= base?.[field] ?? null;
  return filled;
}

function unchanged(snapshot) {
  const now = manualEdit.getState();
  return (
    now.photoPath === snapshot.photoPath &&
    now.adjustments === snapshot.adjustments &&
    now.lrSeamV1 === snapshot.lrSeamV1
  );
}

// One click on Auto runs the chosen combination of existing commands and writes
// one single undoable history step labeled `auto`. Resolves to false when
// nothing was applied, else to { styleName }: the trained style Smart chose.
export async function applyAutoDevelop(options = null) {
  const opened = manualEdit.getState();
  if (isScan(opened) || isInverted(opened)) {
    try {
      if (!(await invertForAuto())) return false;
    } catch (error) {
      showToast(String(error?.message || error), 'error');
      return false;
    }
  }
  const snapshot = manualEdit.getState();
  const base = snapshot.adjustments;
  const photoPath = snapshot.photoPath;
  if (!photoPath || !base || snapshot.loading || photoPath !== opened.photoPath) return false;
  const negative = Boolean(base.film_negative?.enabled);

  // On a negative the film border decides the frame, and it is already cut.
  const doStraighten = Boolean(options?.straighten && base.transform && !negative);
  const doCrop = Boolean(options?.crop && base.transform?.crop && !negative);
  // Silver film has no colour to balance.
  const doWb = Boolean(options?.wb && (negative ? base.film_negative.stock === 'Color' : !snapshot.renderedSource));
  const doSmart = Boolean(options?.smart);

  try {
    // The develop before the Auto is saved first: a step of its own to go back to.
    if (snapshot.saveState !== 'saved') {
      await flushDevelopAutosave().catch(() => {});
      if (!unchanged(snapshot)) return false;
    }

    const cachedCrop = autoCropState.photoPath === photoPath ? autoCropState.suggestion : null;
    // The Auto decides the light on the white the photo keeps: the wand's when WB is on.
    const white = doWb ? autoWhiteBalance(snapshot, readAutoWbMode()).catch(() => null) : Promise.resolve(null);
    const wbSolved = (wb) => Boolean(doWb && wb && (wb.solution || wb.status === 'alreadyBalanced'));
    const auto = (useTaste = false) =>
      white.then((wb) => {
        const overlay = useTaste ? (wbSolved(wb) ? 'tasteWithWhite' : 'taste') : null;
        return autoDevelop({ ...snapshot, adjustments: withWhite(base, wb) }, false, overlay);
      });
    const [baseResult, wbResult, leveled, cropSuggestion] = await Promise.all([
      // Smart: the photographer's trained style; before any style is trained,
      // the onboarding "Your look" on top of Auto. Plain Auto stays neutral.
      doSmart
        ? planSmartForPhotos([photoPath]).then((planned) =>
            planned ?? auto(true).then((res) => ({ ...res, styleName: t('wizard.tasteTitle') })),
          )
        : auto(false),
      white,
      doStraighten ? levelTransform(base.transform).catch(() => null) : Promise.resolve(null),
      doCrop ? (cachedCrop ? Promise.resolve(cachedCrop) : requestAutoCrop(photoPath).catch(() => null)) : Promise.resolve(null),
    ]);

    if (!unchanged(snapshot)) return false;

    const styled = Boolean(baseResult?.plan);
    let next;
    let stampToRecord = null;
    let planToRecord = null;

    if (styled) {
      const entry = baseResult.plan.entries?.[0];
      const outcome = planEntryOutcome(entry);
      if (outcome === 'abstain') throw new Error(t('manualEdit.toast.openFailed'));
      if (outcome === 'invalid') throw new Error(t('manualEdit.stylePacks.noEffect'));
      next = withCapture(entry.verdict.adjustments, base);
      planToRecord = baseResult.plan;
    } else {
      next = { ...baseResult.adjustments };
      stampToRecord = baseResult.stamp;
    }

    if (styled && wbResult?.solution) {
      next = {
        ...next,
        temperature: wbResult.solution.temperature,
        tint: wbResult.solution.tint,
        ...(wbResult.record ? { record: withWhiteRecord(next.record, wbResult.record) } : {}),
      };
    }

    if (baseResult.personal) {
      // The Auto decides the light on the photographer's imprint, the
      // Personal Base's edit and learned correction on top.
      const lit = await autoDevelop({ ...snapshot, adjustments: next }, false, 'personal');
      if (!unchanged(snapshot)) return false;
      next = { ...lit.adjustments };
      stampToRecord = lit.stamp;
    }

    if (doStraighten || doCrop) {
      let nextTransform = leveled ?? next.transform ?? base.transform;
      if (doCrop && cropSuggestion && nextTransform?.crop) {
        autoCropState.photoPath = photoPath;
        autoCropState.suggestion = cropSuggestion;
        const aspect = nextTransform.crop.aspect_ratio ?? 'Original';
        const rect = cropRectForAspect(cropSuggestion, aspect);
        if (rect) {
          const framed = {
            ...nextTransform,
            crop: {
              ...nextTransform.crop,
              left: rect.left,
              top: rect.top,
              right: rect.right,
              bottom: rect.bottom,
              aspect_ratio: aspect,
            },
          };
          const resolved = await resolveCrop(framed, manualEdit.getState());
          if (!unchanged(snapshot)) return false;
          nextTransform = { ...framed, crop: resolved };
        }
      }
      if (nextTransform) next = { ...next, transform: nextTransform };
    }

    if (styled) {
      await setActiveLookPack(null);
      if (!unchanged(snapshot)) return false;
      manualEdit.setActiveLookPack(null);
    }

    manualEdit.setAdjustments(next, { glide: true }, manualEdit.ADJUSTMENTS_FROM_USER, 'auto');

    if (stampToRecord) {
      recordAutoDevelop(photoPath, next, stampToRecord)
        .catch((error) => console.warn('auto develop record', error));
    }
    if (planToRecord) {
      const stateAfter = manualEdit.getState();
      const variant = stateAfter.photoVariants?.find((row) => row.variantId === stateAfter.activeVariantId);
      if (!variant || variant.kind === 'master') {
        recordStylePrediction(planToRecord, true).catch((error) => console.warn('style prediction not recorded', error));
      }
    }
    return { styleName: baseResult.styleName ?? null };
  } catch (error) {
    console.warn('auto develop', error);
    showToast(String(error?.message || error), 'error');
    return false;
  }
}
