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

// A short confirmation shown in the footer status chip, which lives in the
// app-shell island: it travels as a window event.
import { t } from './i18n.js';
import { pasteGroupKeys, pasteSelectionGroups } from '../../features/settings-clipboard.js';

export const STATUS_ECHO_EVENT = 'redlnx:status-echo';

export function echoStatus(text, token = 'var(--primary)') {
  if (!text) return;
  window.dispatchEvent(new CustomEvent(STATUS_ECHO_EVENT, { detail: { text, token } }));
}

const SPELLED_GROUPS = 3;

/// "Basic, Detail, Effects" up to three groups, "{n} groups" beyond.
export function pasteGroupsText(selection, controls) {
  const groups = pasteSelectionGroups(selection, controls);
  if (!groups.length) return '';
  if (groups.length > SPELLED_GROUPS) return t('statusbar.groupsCount', { count: groups.length });
  return groups.map((key) => t(`manualEdit.pasteSettings.groups.${key}`)).join(', ');
}

export function pasteSummaryText(selection, controls) {
  const groups = pasteSelectionGroups(selection, controls);
  return {
    count: groups.length,
    total: pasteGroupKeys().filter((key) => key !== 'negative' || groups.includes(key)).length,
    labels: groups.map((key) => t(`manualEdit.pasteSettings.groups.${key}`)),
  };
}

export function announcePaste(selection, controls, count) {
  const groups = pasteGroupsText(selection, controls);
  if (!groups) return;
  echoStatus(count > 1 ? t('statusbar.pastedMany', { groups, count }) : t('statusbar.pasted', { groups }));
}
