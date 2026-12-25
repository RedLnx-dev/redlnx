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

import { t } from './i18n.js';
import { COLLECTION_COLORS, COLLECTION_ICONS, COLLECTION_ICONS_MORE } from './collection-style.js';
import { GRADING_COLORS, GRADING_RATINGS } from './library/library-grading.js';

function colorChips(current) {
  return [
    { key: '', label: t('catalog.collectionsColorNone'), selected: !current },
    ...COLLECTION_COLORS.map((color) => ({
      key: color.slug,
      label: t('catalog.collectionsColorPick', { name: color.slug }),
      token: color.token,
      selected: current === color.slug,
    })),
  ];
}

function iconChipList(slugs, current) {
  return slugs.map((slug) => ({
    key: slug,
    label: t('catalog.collectionsIconPick', { name: slug }),
    icon: slug,
    selected: current === slug,
  }));
}

function iconChips(current) {
  return [
    { key: '', label: t('catalog.collectionsIconNone'), selected: !current },
    ...iconChipList(COLLECTION_ICONS, current),
  ];
}

// Grading chips read their value back from the photo they act on, so the menu
// doubles as a readout: the star that is already set comes up selected. There
// is no zero chip: none is the absence of a value, reached by choosing the set
// one again.
function ratingChips(current) {
  return GRADING_RATINGS.filter((value) => value > 0).map((value) => ({
    key: String(value),
    label: t('catalog.gradingRating', { stars: value }),
    glyph: { kind: 'rating', value: 1 },
    selected: Number(current || 0) === value,
  }));
}

function labelChips(current) {
  return GRADING_COLORS.filter((color) => color.value > 0).map((color) => ({
    key: String(color.value),
    label: t('catalog.gradingColor', { name: color.name }),
    glyph: { kind: 'color', value: color.value, tone: color.token },
    selected: Number(current || 0) === color.value,
  }));
}

function newFolderRow(onselect) {
  return (
    onselect && {
      id: 'new-folder',
      icon: 'add',
      label: t('catalog.importNewFolder'),
      onselect,
    }
  );
}

// The same rows serve the cull grid and the develop tray. Only the keyboard
// hints differ: an action is bound per context, so a hint borrowed from `cull`
// would print a key that does nothing where the menu was opened.
export function photoMenu(ctx) {
  const keys = ctx.shortcutContext || 'cull';
  return [
    [
      ctx.personCover && {
        id: 'person-cover',
        icon: 'cover',
        label: ctx.personCoverLabel,
        onselect: ctx.personCover,
      },
    ],
    [
      ctx.mergeHdr && {
        id: 'merge-hdr',
        icon: 'batch',
        label: t('catalog.hdrMerge'),
        onselect: ctx.mergeHdr,
      },
      ctx.mergePanorama && {
        id: 'merge-panorama',
        icon: 'batch',
        label: t('catalog.panoramaMerge'),
        onselect: ctx.mergePanorama,
      },
      ctx.groupStack && {
        id: 'stack-group',
        icon: 'batch',
        label: t('catalog.stackGroup'),
        onselect: ctx.groupStack,
      },
      ctx.unstackMerge && {
        id: 'merge-unstack',
        icon: 'batch',
        label: t(ctx.unstackPair ? 'catalog.pairSeparate' : 'catalog.mergeUnstack'),
        onselect: ctx.unstackMerge,
      },
      ctx.restackMerge && {
        id: 'merge-restack',
        icon: 'batch',
        label: t('catalog.mergeRestack'),
        onselect: ctx.restackMerge,
      },
    ],
    [
      ctx.develop && {
        id: 'develop',
        icon: 'develop',
        label: t('shortcuts.actions.developPhoto'),
        shortcut: keys === 'cull' ? 'cull.develop' : null,
        onselect: ctx.develop,
      },
    ],
    [
      // A flag that is already set comes up checked, and choosing it again clears it.
      ctx.pick && {
        id: 'pick',
        icon: 'pick',
        label: t('catalog.gradingPick'),
        shortcut: `${keys}.pick`,
        selected: ctx.flag === 1,
        onselect: ctx.flag === 1 ? ctx.unflag : ctx.pick,
      },
      ctx.reject && {
        id: 'reject',
        icon: 'reject',
        label: t('catalog.gradingReject'),
        shortcut: `${keys}.reject`,
        selected: ctx.flag === -1,
        onselect: ctx.flag === -1 ? ctx.unflag : ctx.reject,
      },
      ctx.toggleFavourite && {
        id: 'favourite',
        icon: 'heart',
        label: t(ctx.favourite ? 'catalog.favouriteRemove' : 'catalog.favouriteAdd'),
        onselect: ctx.toggleFavourite,
      },
    ],
    [
      ctx.setRating && {
        id: 'rating',
        kind: 'chips',
        label: t('catalog.gradingRatings'),
        items: ratingChips(ctx.rating),
        onpick: (key) => ctx.setRating(Number(key) === ctx.rating ? 0 : Number(key)),
      },
      ctx.setColorLabel && {
        id: 'color-label',
        kind: 'chips',
        label: t('catalog.gradingColors'),
        items: labelChips(ctx.colorLabel),
        onpick: (key) => ctx.setColorLabel(Number(key) === ctx.colorLabel ? 0 : Number(key)),
      },
    ],
    [
      ctx.copySettings && {
        id: 'copy-settings',
        icon: 'copy',
        label: t('manualEdit.pasteSettings.copy'),
        shortcut: `${keys}.copySettings`,
        onselect: ctx.copySettings,
      },
      ctx.pasteSettings && {
        id: 'paste-settings',
        icon: 'paste',
        label: t('manualEdit.pasteSettings.paste'),
        shortcut: `${keys}.pasteSettings`,
        disabled: !ctx.hasClipboard,
        reason: t('catalog.menuClipboardEmpty'),
        onselect: ctx.pasteSettings,
      },
    ],
    [
      ctx.newVariant && {
        id: 'variant-new',
        icon: 'add',
        label: t('manualEdit.variants.new'),
        shortcut: keys === 'develop' ? 'develop.newVariant' : null,
        onselect: ctx.newVariant,
      },
      ctx.duplicateVariant && {
        id: 'variant-duplicate',
        icon: 'copy',
        label: t('manualEdit.variants.duplicate'),
        onselect: ctx.duplicateVariant,
      },
      ctx.renameVariant && {
        id: 'variant-rename',
        icon: 'rename',
        label: t('manualEdit.variants.rename'),
        onselect: ctx.renameVariant,
      },
      ctx.saveVariant && {
        id: 'variant-save',
        icon: 'check',
        label: t('manualEdit.variants.save'),
        onselect: ctx.saveVariant,
      },
      ctx.deleteVariant && {
        id: 'variant-delete',
        icon: 'remove',
        label: t('manualEdit.variants.delete'),
        danger: true,
        onselect: ctx.deleteVariant,
      },
    ],
    [
      ctx.editInBatch && {
        id: 'batch',
        icon: 'batch',
        label: t('catalog.batchEditInBatch'),
        onselect: ctx.editInBatch,
      },
      ctx.editIptc && {
        id: 'edit-iptc',
        icon: 'person',
        label: t('iptc.edit'),
        onselect: ctx.editIptc,
      },
      ctx.renamePhotos && {
        id: 'rename-photos',
        icon: 'rename',
        label: t('catalog.renamePhotos'),
        shortcut: keys === 'cull' ? 'cull.rename' : null,
        onselect: ctx.renamePhotos,
      },
      ctx.timeSync && {
        id: 'time-sync',
        icon: 'time',
        label: t('catalog.timeSyncAction'),
        onselect: ctx.timeSync,
      },
      ctx.setLocation && {
        id: 'set-location',
        icon: 'location',
        label: t('catalog.setLocation'),
        onselect: ctx.setLocation,
      },
      ctx.gpxGeotag && {
        id: 'gpx-geotag',
        icon: 'location',
        label: t('catalog.gpxAction'),
        onselect: ctx.gpxGeotag,
      },
      ctx.compare && {
        id: 'compare',
        icon: 'compare',
        label: t('catalog.compareAction'),
        onselect: ctx.compare,
      },
    ],
    [
      ctx.selectAll && {
        id: 'select-all',
        icon: 'select-all',
        label: t('catalog.selectionAll'),
        shortcut: `${keys}.selectAll`,
        onselect: ctx.selectAll,
      },
      ctx.clearSelection && {
        id: 'clear-selection',
        icon: 'clear-selection',
        label: t('catalog.selectionClear'),
        onselect: ctx.clearSelection,
      },
    ],
    [
      ctx.useAsReference && {
        id: 'use-as-reference',
        icon: 'compare',
        label: t('manualEdit.selectionTray.useAsReference'),
        shortcut: `${keys}.referenceView`,
        onselect: ctx.useAsReference,
      },
      ctx.editExternally?.label && {
        id: 'edit-external',
        icon: 'transfer',
        label: ctx.editExternally.label,
        shortcut: `${keys}.editExternal`,
        onselect: ctx.editExternally.run,
      },
      ctx.editExternally?.reopenLabel && {
        id: 'edit-external-reopen',
        icon: 'transfer',
        label: ctx.editExternally.reopenLabel,
        onselect: ctx.editExternally.reopen,
      },
      ctx.editExternally && {
        id: 'edit-external-other',
        icon: 'transfer',
        label: t('catalog.editInOther'),
        submenu: ctx.editExternally.programs,
        onselect: ctx.editExternally.browse,
      },
      ctx.printSheet && {
        id: 'print',
        icon: 'print',
        label: t('print.open'),
        shortcut: 'global.print',
        onselect: ctx.printSheet,
      },
      ctx.reveal && {
        id: 'reveal',
        icon: 'reveal',
        label: t('catalog.folderReveal'),
        onselect: ctx.reveal,
      },
    ],
    [
      ctx.relocate && {
        id: 'relocate',
        icon: 'relocate',
        label: t('catalog.relocateAction'),
        onselect: ctx.relocate,
      },
      ctx.removeFromCatalog && {
        id: 'remove-catalog',
        icon: 'remove',
        label: t('catalog.removeCatalogAction'),
        danger: true,
        onselect: ctx.removeFromCatalog,
      },
      ctx.deleteFromDisk && {
        id: 'delete-disk',
        icon: 'delete-disk',
        label: t(ctx.deleteCount === 1 ? 'catalog.deleteDiskActionOne' : 'catalog.deleteDiskAction'),
        danger: true,
        onselect: ctx.deleteFromDisk,
      },
    ],
  ];
}

export function scopeMenu(ctx) {
  return [
    [
      ctx.autoCull && {
        id: 'auto-cull',
        icon: 'cull',
        label: t('catalog.cullAssistCollectionMenu'),
        onselect: ctx.autoCull,
      },
      ctx.editInBatch && {
        id: 'batch',
        icon: 'batch',
        label: t('catalog.batchEditInBatch'),
        onselect: ctx.editInBatch,
      },
      ctx.setLocation && {
        id: 'set-location',
        icon: 'location',
        label: t('catalog.setLocation'),
        onselect: ctx.setLocation,
      },
      ctx.findPeople && {
        id: 'find-people',
        icon: 'person',
        label: t('people.findMenu'),
        onselect: ctx.findPeople,
      },
    ],
    [
      newFolderRow(ctx.newFolder),
      ctx.newChild && {
        id: 'new-child',
        icon: 'add',
        label: t('catalog.collectionsNewChild'),
        onselect: ctx.newChild,
      },
      ctx.editRules && {
        id: 'edit-rules',
        icon: 'filter',
        label: t('catalog.smartEditRules'),
        onselect: ctx.editRules,
      },
      ctx.rename && {
        id: 'rename',
        icon: 'rename',
        label: t('catalog.collectionsRename'),
        onselect: ctx.rename,
      },
      ctx.setCover && {
        id: 'set-cover',
        icon: 'cover',
        label: t('catalog.collectionsSetCover'),
        onselect: ctx.setCover,
      },
    ],
    [
      ctx.toggleTarget && {
        id: 'target',
        icon: 'target',
        label: ctx.targeted ? t('catalog.collectionsClearTarget') : t('catalog.collectionsSetTarget'),
        onselect: ctx.toggleTarget,
      },
      ctx.togglePin && {
        id: 'pin',
        icon: 'heart',
        label: t(ctx.pinned ? 'catalog.favouriteRemove' : 'catalog.favouriteAdd'),
        onselect: ctx.togglePin,
      },
    ],
    [
      ctx.setColor && {
        id: 'color',
        kind: 'chips',
        label: t('catalog.collectionsColor'),
        items: colorChips(ctx.color),
        onpick: ctx.setColor,
      },
      ctx.setIcon && {
        id: 'icon',
        kind: 'chips',
        label: t('catalog.collectionsIcon'),
        items: iconChips(ctx.icon),
        more: iconChipList(COLLECTION_ICONS_MORE, ctx.icon),
        moreLabel: t('jobs.opsMore'),
        moreOpen: COLLECTION_ICONS_MORE.includes(ctx.icon),
        onpick: ctx.setIcon,
      },
    ],
    [
      ctx.toggleTrain && {
        id: 'train-include',
        icon: 'train',
        label: ctx.trainIncluded ? t('catalog.trainExclude') : t('catalog.trainInclude'),
        onselect: ctx.toggleTrain,
      },
    ],
    [
      ctx.reveal && {
        id: 'reveal',
        icon: 'reveal',
        label: t('catalog.folderReveal'),
        onselect: ctx.reveal,
      },
    ],
    [
      ctx.restoreTrashed && {
        id: 'trash-restore',
        icon: 'relocate',
        label: t('catalog.trashRestore', { count: ctx.trashed?.items ?? 0 }),
        disabled: !ctx.trashed?.items,
        reason: t('catalog.trashEmpty'),
        onselect: ctx.restoreTrashed,
      },
      ctx.purgeTrashed && {
        id: 'trash-purge',
        icon: 'remove',
        label: ctx.trashed?.expiring
          ? t('catalog.trashPurgeExpiring', {
              count: ctx.trashed.items,
              expiring: ctx.trashed.expiring,
            })
          : t('catalog.trashPurge', { count: ctx.trashed?.items ?? 0 }),
        disabled: !ctx.trashed?.items,
        reason: t('catalog.trashEmpty'),
        danger: true,
        onselect: ctx.purgeTrashed,
      },
    ],
    [
      ctx.remove && {
        id: 'delete',
        icon: 'remove',
        label: t('catalog.collectionsDelete'),
        danger: true,
        onselect: ctx.remove,
      },
    ],
  ];
}

export function importFolderMenu(ctx) {
  return [
    [
      newFolderRow(ctx.newFolder),
      ctx.rename && {
        id: 'rename-folder',
        icon: 'rename',
        label: t('catalog.importRenameFolder'),
        onselect: ctx.rename,
      },
    ],
  ];
}

export function importCandidateMenu(ctx) {
  return [
    [
      ctx.preview && {
        id: 'preview',
        icon: 'view',
        label: t('catalog.viewerOpen'),
        onselect: ctx.preview,
      },
    ],
    [
      ctx.pick && {
        id: 'pick',
        icon: 'pick',
        label: t('catalog.gradingPick'),
        shortcut: 'cull.pick',
        selected: ctx.flag === 'pick',
        onselect: ctx.flag === 'pick' ? ctx.unflag : ctx.pick,
      },
      ctx.reject && {
        id: 'reject',
        icon: 'reject',
        label: t('catalog.gradingReject'),
        shortcut: 'cull.reject',
        selected: ctx.flag === 'reject',
        onselect: ctx.flag === 'reject' ? ctx.unflag : ctx.reject,
      },
    ],
  ];
}

export function viewerBackgroundMenu(ctx) {
  return [
    ctx.backgrounds.map((background) => ({
      id: background.key,
      label: t(background.labelKey),
      selected: background.key === ctx.current,
      onselect: () => ctx.choose(background.key),
    })),
  ];
}
