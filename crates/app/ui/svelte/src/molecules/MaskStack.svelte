<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script>
  import { tick } from 'svelte';
  import { reorder } from '../lib/motion-transitions.js';
  import MaskRow from './MaskRow.svelte';
  import { maskData, maskKind, maskOwnName, maskType } from '../lib/masks.js';
  import { t } from '../lib/i18n.js';

  let { rows, masks, activeId, statuses, onselect, onupdate, ondelete, onduplicate, onmove, oncombine } = $props();

  /// In the photographer's words: a top-level mask by its name (`Mask N`
  /// counted from the oldest when the source left it unnamed), a component by
  /// what it selects and how it joins the mask.
  function title(row) {
    if (row.parentId == null) {
      const name = maskOwnName(row.mask) || t('manualEdit.masks.maskNumber', { number: masks.length - row.index });
      // Under its person a part needs only its own name.
      const owner = layout.nested.has(row.id)
        ? t('manualEdit.masks.faceParts.partName', {
          person: t('manualEdit.masks.faceParts.personNumber', { number: personIndex(row) + 1 }), part: '',
        })
        : '';
      return owner && name.startsWith(owner) ? name.slice(owner.length) : name;
    }
    const what = maskType(row.mask) === 'Combined'
      ? maskOwnName(row.mask) || t(`manualEdit.masks.types.${maskKind(maskData(row.mask).components[0])}`)
      : t(`manualEdit.masks.types.${maskKind(row.mask)}`);
    return row.mode && row.mode !== 'Add' ? t(`manualEdit.masks.joins.${row.mode}`, { name: what }) : what;
  }
  // A person's parts sit right above the whole person (each layer paints
  // over the ones below) and read as that person's layers: the person heads
  // the block and the parts follow, indented. They stay masks of their own,
  // each with its adjustments; dragging one out of the block unhooks it.
  const personIndex = (row) => maskData(row.mask).people_options?.person_index;
  const isEntirePerson = (row) => maskKind(row.mask) === 'Object' && personIndex(row) != null;
  const isPart = (row) => maskKind(row.mask) === 'People' && personIndex(row) != null &&
    !maskData(row.mask).people_options?.all_people;
  const layout = $derived.by(() => {
    const units = [];
    for (const row of rows) {
      if (row.parentId == null) units.push([row]);
      else units.at(-1)?.push(row);
    }
    const shown = [];
    const nested = new Set();
    let parts = [];
    const flush = () => {
      shown.push(...parts.flat());
      parts = [];
    };
    for (const unit of units) {
      const [head] = unit;
      if (parts.length && personIndex(parts[0][0]) !== personIndex(head)) flush();
      if (isPart(head) && unit.length === 1) {
        parts.push(unit);
      } else if (isEntirePerson(head) && parts.length) {
        shown.push(...unit);
        for (const [part] of parts) nested.add(part.id);
        shown.push(...parts.flat());
        parts = [];
      } else {
        flush();
        shown.push(...unit);
      }
    }
    flush();
    return { shown, nested };
  });
  const depthOf = (row) => row.depth + (layout.nested.has(row.id) ? 1 : 0);
  function meta(row) {
    if (row.parentId != null || maskType(row.mask) === 'Combined') return '';
    return isEntirePerson(row) ? t('manualEdit.masks.faceParts.entirePerson') : t(`manualEdit.masks.types.${maskKind(row.mask)}`);
  }
  let stack = $state(null);
  let dragFrom = $state(null);
  let dropTarget = $state(null);

  export async function focusSelection(id) {
    await tick();
    const button = [...(stack?.querySelectorAll('[data-mask-select]') ?? [])]
      .find((node) => node.dataset.maskSelect === (id ?? activeId));
    button?.focus();
  }

  function navigate(row, key) {
    const shown = layout.shown;
    const index = shown.findIndex((entry) => entry.id === row.id);
    const target = key === 'Home' ? shown[0]
      : key === 'End' ? shown.at(-1)
      : key === 'ArrowLeft' ? shown.find((entry) => entry.id === row.ownerId)
      : key === 'ArrowRight' ? shown.find((entry) => entry.ownerId === row.id)
      : shown[index + (key === 'ArrowUp' ? -1 : 1)];
    if (!target) return;
    onselect?.(target.id);
    void focusSelection(target.id);
  }

  // A press on a row becomes a drag only once it moves a few pixels, so a
  // click still selects; the eye, the menu and the name field never drag.
  const DRAG_THRESHOLD = 4;
  let pressed = null;
  function startPointerDrag(index, event) {
    if (event.button !== 0 || event.target.closest?.('input, button:not(.mask-main)')) return;
    pressed = { index, x: event.clientX, y: event.clientY };
  }

  function movePointerDrag(event) {
    if (pressed && !dragFrom) {
      if (Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) < DRAG_THRESHOLD) return;
      event.currentTarget.setPointerCapture?.(event.pointerId);
      dragFrom = layout.shown[pressed.index];
      onselect?.(dragFrom.id);
      dropTarget = dragFrom.id;
    }
    if (!dragFrom || !stack) return;
    event.preventDefault();
    const point = (event.getCoalescedEvents?.() ?? [event]).at(-1);
    const index = [...stack.children].findIndex((row) => {
      const bounds = row.getBoundingClientRect();
      return point.clientY >= bounds.top && point.clientY <= bounds.bottom;
    });
    const target = layout.shown[index];
    dropTarget = target?.parentId === dragFrom.parentId ? target.id : null;
  }

  function finishPointerDrag(event) {
    pressed = null;
    if (!dragFrom) return;
    event.preventDefault();
    const id = dragFrom.id;
    if (dropTarget && dropTarget !== id) onmove?.(id, dropTarget);
    cancelPointerDrag();
    void focusSelection(id);
  }

  function cancelPointerDrag() {
    pressed = null;
    dragFrom = null;
    dropTarget = null;
  }

  function moveWithKeyboard(row, delta) {
    const target = rows.find((entry) => entry.parentId === row.parentId && entry.index === row.index + delta);
    if (target) {
      onselect?.(row.id);
      onmove?.(row.id, target.id);
      void focusSelection(row.id);
    }
  }
</script>

<div class="mask-stack" bind:this={stack} role="tree" aria-label={t('manualEdit.masks.stack')}>
  {#each layout.shown as row, index (row.id)}
    <div class="mask-level" animate:reorder role="none">
    <div class="mask-level-content" role="none">
    <MaskRow
      mask={row.mask}
      {index}
      depth={depthOf(row)}
      siblingIndex={row.index}
      siblingCount={rows.filter((entry) => entry.parentId === row.parentId).length}
      title={title(row)}
      meta={meta(row)}
      topLevel={row.parentId == null}
      active={row.id === activeId}
      status={statuses[row.id]}
      dragging={dragFrom?.id === row.id}
      dropTarget={dropTarget === row.id}
      onselect={() => onselect?.(row.id)}
      onenabled={(value) => onupdate?.(row.id, 'enabled', value)}
      onrename={(value) => onupdate?.(row.id, 'name', value)}
      onupdate={(path, value) => onupdate?.(row.id, path, value)}
      oncombine={(mode, type) => oncombine?.(row.id, mode, type)}
      ondelete={() => ondelete?.(row.id)}
      onduplicate={() => onduplicate?.(row.id)}
      onmove={(delta) => moveWithKeyboard(row, delta)}
      onnavigate={(key) => navigate(row, key)}
      onpointerstart={startPointerDrag}
      onpointermove={movePointerDrag}
      onpointerfinish={finishPointerDrag}
      onpointercancel={cancelPointerDrag}
    />
    </div>
    </div>
  {/each}
</div>

<style>
  .mask-level { display: flex; min-width: 0; }
  .mask-level-content { flex: 1; min-width: 0; }
  .mask-stack {
    display: grid;
    min-width: 0;
    border-top: 1px solid var(--border);
  }
</style>
