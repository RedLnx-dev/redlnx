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

import { messages as en } from './locales/en.js';
import { messages as it } from './locales/it.js';
import { messages as fr } from './locales/fr.js';
import { messages as de } from './locales/de.js';
import { messages as zhCN } from './locales/zh-CN.js';
import { messages as ptBR } from './locales/pt-BR.js';
import { messages as es } from './locales/es.js';
import { messages as ja } from './locales/ja.js';
import { messages as ko } from './locales/ko.js';
import { messages as nl } from './locales/nl.js';
import { messages as pl } from './locales/pl.js';
import { messages as ru } from './locales/ru.js';
import { messages as zhTW } from './locales/zh-TW.js';
import { messages as sv } from './locales/sv.js';
import { messages as nb } from './locales/nb.js';
import { messages as th } from './locales/th.js';
import { messages as tr } from './locales/tr.js';
import { messages as id } from './locales/id.js';
import { messages as vi } from './locales/vi.js';
import { messages as uk } from './locales/uk.js';
import { messages as hi } from './locales/hi.js';
import { messages as ar } from './locales/ar.js';

const MESSAGES = {
  en,
  it,
  fr,
  de,
  'zh-CN': zhCN,
  'pt-BR': ptBR,
  es,
  ja,
  ko,
  nl,
  pl,
  ru,
  'zh-TW': zhTW,
  sv,
  nb,
  th,
  tr,
  id,
  vi,
  uk,
  hi,
  ar
};

const SUPPORTED_LANGUAGES = new Set(Object.keys(MESSAGES));
let currentLanguage = 'en';

export function normalizeLanguage(language) {
  const value = String(language || '').trim();
  return SUPPORTED_LANGUAGES.has(value) ? value : 'en';
}

export function setLanguage(language) {
  currentLanguage = normalizeLanguage(language);
  document.documentElement.lang = currentLanguage;
  document.documentElement.dir = currentLanguage === 'ar' ? 'rtl' : 'ltr';
}

export function getLanguage() {
  return currentLanguage;
}

export function t(key, values = {}) {
  const value = resolveMessage(MESSAGES[currentLanguage], key) ?? resolveMessage(MESSAGES.en, key) ?? key;
  const replacements = values.plural === 's' && !['en', 'fr', 'pt-BR', 'es'].includes(currentLanguage)
    ? { ...values, plural: '' }
    : values;
  return Object.entries(replacements).reduce(
    (text, [name, replacement]) => text.replaceAll(`{${name}}`, String(replacement)),
    value
  );
}

export function applyTranslations(root = document) {
  root.querySelectorAll('[data-i18n]').forEach((node) => {
    node.textContent = t(node.dataset.i18n);
  });
  root.querySelectorAll('[data-i18n-aria-label]').forEach((node) => {
    node.setAttribute('aria-label', t(node.dataset.i18nAriaLabel));
  });
  root.querySelectorAll('[data-i18n-alt]').forEach((node) => {
    node.setAttribute('alt', t(node.dataset.i18nAlt));
  });
  root.querySelectorAll('[data-i18n-placeholder]').forEach((node) => {
    node.setAttribute('placeholder', t(node.dataset.i18nPlaceholder));
  });
}

function resolveMessage(source, key) {
  return String(key || '').split('.').reduce((cursor, part) => cursor?.[part], source);
}
