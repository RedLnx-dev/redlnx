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
  // Cover row: the focused cover is wide with its name and actions, neighbours
  // narrower, the rest slivers. Pointer, wheel or arrows move the focus; a
  // click on the focused cover opens it.
  import { contextTarget, openContextMenu } from '../lib/context-menu.svelte.js';
  import { consumeDndClick, dndTarget, libraryDrag } from '../lib/library/library-dnd.svelte.js';
  import { observeTheme } from '../motion/surface-kit.js';
  import Button from '../atoms/Button.svelte';

  let { items = [], openLabel = '', menuLabel = '', onthumb, placeholder } = $props();

  // Long enough that a pointer crossing the slivers on its way to another
  // cover does not open each one it passes.
  const HOVER_INTENT_MS = 110;
  // Pointer travel needed after a focus move before hover moves it again:
  // the row slides under a still pointer and would otherwise run on by itself.
  const HOVER_SLOP_PX = 16;
  const WHEEL_STEP_MS = 110;

  let focus = $state(0);
  let hoverTimer = null;
  let pending = -1;
  let pointer = { x: 0, y: 0 };
  let anchor = null;
  let wheelAt = 0;

  // How many covers stand in the row at once; the rest are folded away past
  // its ends and unfold as the focus walks toward them.
  const WINDOW = 7;

  const at = $derived(Math.min(focus, Math.max(items.length - 1, 0)));
  const first = $derived(Math.max(0, Math.min(at - Math.floor(WINDOW / 2), items.length - WINDOW)));
  const away = (index) => index < first || index >= first + WINDOW;

  // Flex shares. The final focus width is computed up front so its text lays
  // out once instead of re-wrapping through the move.
  const GROW = { focus: 5, near: 2.2, sliver: 1.3 };
  const shown = $derived(Math.min(items.length, WINDOW));
  const focusShare = $derived.by(() => {
    const near = (at > first ? 1 : 0) + (at < first + shown - 1 ? 1 : 0);
    return GROW.focus / (GROW.focus + GROW.near * near + GROW.sliver * (shown - 1 - near));
  });
  // The widest a focus gets: at an end of the row, with one neighbour.
  const coverShare = $derived(
    shown < 2 ? 1 : GROW.focus / (GROW.focus + GROW.near + GROW.sliver * (shown - 2)),
  );

  // Once per item: loading a cover republishes the items, and asking again on
  // each republication would never settle.
  const ensured = new Set();
  $effect(() => {
    for (const item of items) {
      if (ensured.has(item.key)) continue;
      ensured.add(item.key);
      item.ensureCover?.();
    }
  });
  // The focused item asks for a sharper cover once, only after the focus
  // rests, or a sweep orders a large preview per cover.
  const LARGE_REST_MS = 220;
  const enlarged = new Set();
  $effect(() => {
    const item = items[at];
    if (!item?.ensureLarge || enlarged.has(item.key)) return;
    const timer = setTimeout(() => {
      enlarged.add(item.key);
      item.ensureLarge();
    }, LARGE_REST_MS);
    return () => clearTimeout(timer);
  });
  $effect(() => () => clearTimeout(hoverTimer));

  // The row takes its new layout at once and each item slides from where it
  // was: a translate and a clip, so the compositor moves already painted
  // layers. Animating the flex shares relaid and repainted every cover on
  // every frame. The image inside an item is centred and keeps one size, so the
  // item's centre carries it and the clip decides how much of it shows.
  let row = $state(null);
  let before = null;
  const slides = new WeakMap();
  // WebKitGTK drops `round calc(...)` inside `clip-path: inset(...)`, leaving
  // the photo corners square past the curved border. Resolve the numeric px
  // corner radius once (and on theme switches) so clip-path rounds cleanly at
  // rest without touching the compositor-only slide animation.
  let resolvedRound = $state('');
  function syncRound() {
    const sample = row?.firstElementChild;
    if (!sample) return;
    resolvedRound = getComputedStyle(sample).borderTopLeftRadius || '';
  }
  $effect(() => {
    void items.length;
    if (!row) return;
    syncRound();
    return observeTheme(syncRound);
  });

  function inset(value) {
    const match = /^inset\(([^)]*?)(?:\s+round\b[^)]*)?\)$/.exec(value);
    if (!match) return [0, 0];
    const [top, right = top, , left = right] = match[1].trim().split(/\s+/).map(parseFloat);
    return [left, right];
  }

  function geometry() {
    const seen = new Map();
    for (const el of row.children) {
      const box = el.getBoundingClientRect();
      const [left, right] = inset(getComputedStyle(el).clipPath);
      seen.set(el, { centre: box.left + box.width / 2, left: box.left + left, right: box.right - right });
    }
    return seen;
  }

  function slide(was) {
    for (const el of row.children) slides.get(el)?.cancel();
    const style = getComputedStyle(row);
    const duration = parseFloat(style.getPropertyValue('--dur-spring'));
    if (!(duration >= 1)) return;
    const easing = style.getPropertyValue('--ease-drawer').trim() || 'ease';
    for (const el of row.children) {
      const from = was.get(el);
      if (!from) continue;
      const box = el.getBoundingClientRect();
      const dx = from.centre - (box.left + box.width / 2);
      const left = from.left - (box.left + dx);
      const right = box.right + dx - from.right;
      if (Math.max(Math.abs(dx), Math.abs(left), Math.abs(right)) < 0.5) continue;
      const round = getComputedStyle(el).borderTopLeftRadius;
      slides.set(el, el.animate([
        { transform: `translateX(${dx}px)`, clipPath: `inset(0 ${right}px 0 ${left}px round ${round})` },
        { transform: 'translateX(0)', clipPath: `inset(0 0 0 0 round ${round})` },
      ], { duration, easing }));
    }
  }

  $effect.pre(() => {
    void at;
    void first;
    if (row) before = geometry();
  });
  $effect(() => {
    void at;
    void first;
    if (!row || !before) return;
    const was = before;
    before = null;
    slide(was);
  });

  // The sharper cover replaces the thumbnail only once it is decoded: swapping
  // the source straight away showed an empty frame while it decoded.
  function steadySrc(node, src) {
    let wanted = src;
    if (src) node.src = src;
    return {
      update(next) {
        if (!next || next === wanted) return;
        wanted = next;
        const probe = new Image();
        probe.src = next;
        probe.decode().catch(() => {}).then(() => {
          if (wanted === next) node.src = next;
        });
      },
    };
  }

  function settle() {
    clearTimeout(hoverTimer);
    pending = -1;
  }

  function moveFocus(index) {
    settle();
    focus = index;
    anchor = { ...pointer };
  }

  function point(index, event) {
    pointer = { x: event.clientX, y: event.clientY };
    if (index === at) return settle();
    if (anchor && Math.hypot(pointer.x - anchor.x, pointer.y - anchor.y) < HOVER_SLOP_PX) return;
    if (index === pending) return;
    settle();
    pending = index;
    hoverTimer = setTimeout(() => moveFocus(index), HOVER_INTENT_MS);
  }

  function leave() {
    settle();
    anchor = null;
  }

  function step(delta) {
    const next = Math.max(0, Math.min(items.length - 1, at + delta));
    if (next === at) return false;
    moveFocus(next);
    return true;
  }

  function wheel(event) {
    const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
    if (!delta) return;
    const now = performance.now();
    if (now - wheelAt < WHEEL_STEP_MS) {
      event.preventDefault();
      return;
    }
    // At an end the wheel is the page's again.
    if (!step(delta > 0 ? 1 : -1)) return;
    wheelAt = now;
    event.preventDefault();
  }

  function activate(event, index) {
    if (consumeDndClick()) return;
    if (index !== at) {
      moveFocus(index);
      return;
    }
    settle();
    items[index].open?.(event);
  }

  function key(event, index) {
    if (event.target !== event.currentTarget) return;
    if (event.key === 'Enter') activate(event, index);
    else if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
      if (!step(event.key === 'ArrowRight' ? 1 : -1)) return;
      event.currentTarget.parentElement.children[at]?.focus();
    } else return;
    event.preventDefault();
  }
</script>

<div
  bind:this={row}
  class="carousel"
  role="list"
  style:--grow-focus={GROW.focus}
  style:--grow-near={GROW.near}
  style:--grow-sliver={GROW.sliver}
  style:--shown={shown}
  style:--focus-share={focusShare}
  style:--cover-share={coverShare}
  style:--carousel-round={resolvedRound || null}
  onwheel={wheel}
  onpointermove={(event) => (pointer = { x: event.clientX, y: event.clientY })}
  onpointerleave={leave}
>
  {#each items as item, index (item.key)}
    {@const dnd = item.dnd ? { key: item.key, label: item.label } : null}
    <div
      class="carousel-item"
      class:is-focus={index === at}
      class:is-near={Math.abs(index - at) === 1}
      class:is-away={away(index)}
      class:drop-hover={Boolean(dnd) && libraryDrag.overKey === item.key}
      role="button"
      tabindex={away(index) ? -1 : 0}
      aria-label={item.label}
      aria-current={index === at}
      onpointerenter={(event) => point(index, event)}
      onpointermove={(event) => point(index, event)}
      onfocus={() => index !== at && moveFocus(index)}
      onclick={(event) => activate(event, index)}
      onkeydown={(event) => key(event, index)}
      ondragstart={(event) => event.preventDefault()}
      use:dndTarget={dnd}
      use:contextTarget={() => item.contextRows?.()}
    >
      <div class="carousel-cover">
        {#if item.cover}
          <!-- Once an item has its sharper cover it keeps it out of focus too:
               going back to the thumbnail would decode both again on every pass. -->
          <img use:steadySrc={item.coverLarge || item.cover} alt="" decoding="async" />
        {:else}
          {@render placeholder?.(item)}
        {/if}
      </div>

      <div class="carousel-body" inert={index !== at}>
        <div class="carousel-top">
          {#if item.contextRows}
            <button
              class="carousel-act"
              type="button"
              aria-label={menuLabel}
              onclick={(event) => {
                event.stopPropagation();
                openContextMenu(event, item.contextRows());
              }}
            >
              <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
                <circle cx="3.5" cy="8" r="1.4" fill="currentColor" />
                <circle cx="8" cy="8" r="1.4" fill="currentColor" />
                <circle cx="12.5" cy="8" r="1.4" fill="currentColor" />
              </svg>
            </button>
          {/if}
        </div>

        <div class="carousel-foot">
          <p class="carousel-name" title={item.label}>{item.label}</p>
          {#if item.meta || item.ago}
            <div class="carousel-facts">
              {#if item.meta}<span class="carousel-fact">{item.meta}</span>{/if}
              {#if item.ago}
                <span class="carousel-fact">
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <circle cx="8" cy="8" r="5.6" />
                    <path d="M8 4.8V8l2.2 1.4" />
                  </svg>
                  {item.ago}
                </span>
              {/if}
            </div>
          {/if}
          {#if item.thumbs?.length}
            <div class="carousel-strip">
              {#each item.thumbs as thumb (thumb.path)}
                <button
                  class="carousel-chip"
                  type="button"
                  aria-label={thumb.path}
                  onclick={(event) => {
                    event.stopPropagation();
                    onthumb?.(thumb);
                  }}
                >
                  <img src={thumb.url} alt="" loading="lazy" />
                </button>
              {/each}
              {#if item.extra > 0}<span class="carousel-more">+{item.extra}</span>{/if}
            </div>
          {/if}
          <div class="carousel-action">
            <Button
              size="sm"
              onclick={(event) => {
                event.stopPropagation();
                item.open?.(event);
              }}
            >{item.openLabel ?? openLabel}</Button>
          </div>
        </div>
      </div>
    </div>
  {/each}
</div>

<style>
  .carousel {
    --carousel-move: var(--dur-spring) var(--ease-drawer);
    --carousel-gap: var(--space-xs);
    display: flex;
    flex: 1;
    min-height: var(--console-card-min);
    min-width: 0;
    /* The gap is each item's own margin, so a folded item gives it up too. */
    margin-inline-start: calc(var(--carousel-gap) * -1);
    container-type: inline-size;
  }

  /* Three sizes, as shares of the row: a sliver, a neighbour, the focus. */
  .carousel-item {
    --carousel-border: var(--border);
    position: relative;
    box-sizing: border-box;
    flex: var(--grow-sliver) 1 0;
    min-width: 0;
    margin-inline-start: var(--carousel-gap);
    isolation: isolate;
    /* The clip, not overflow, crops the item: a slide widens it past its box
       for a moment and overflow would cut the cover at the box edge. */
    clip-path: inset(0 round var(--carousel-round, var(--radius-lg)));
    border-radius: var(--radius-lg);
    background: var(--media-bg);
    cursor: pointer;
    transition: opacity var(--carousel-move);
  }
  /* Crisp 1px border painted above the cover inside the clip so curved corners
     never alias against or disappear behind the photo. */
  .carousel-item::after {
    content: '';
    position: absolute;
    inset: 0;
    z-index: 2;
    border: 1px solid var(--carousel-border);
    border-radius: var(--radius-lg);
    pointer-events: none;
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .carousel-item.is-near {
    flex-grow: var(--grow-near);
  }
  .carousel-item.is-focus {
    --carousel-border: var(--primary-border);
    flex-grow: var(--grow-focus);
  }
  .carousel-item.is-away {
    flex-grow: 0;
    margin-inline-start: 0;
    opacity: 0;
    pointer-events: none;
  }
  .carousel-item.drop-hover {
    --carousel-border: var(--primary);
  }
  .carousel-item:focus-visible {
    --carousel-border: var(--text-bright);
    outline: none;
  }

  /* Out of the flow, like the body: the row's height is the gallery's, never
     a photo's own proportions or a title's second line. */
  .carousel-cover {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--text-muted);
  }
  /* The photo keeps one size, the widest a focus gets, centred in its item:
     the item moving only uncovers more or less of it. A photo resized on
     every frame of the move is what made it stutter. */
  .carousel-cover img,
  .carousel-cover::after {
    position: absolute;
    top: 0;
    left: 50%;
    width: calc((100cqw - var(--shown) * var(--carousel-gap)) * var(--cover-share));
    height: 100%;
    transform: translateX(-50%);
  }
  /* Its own layer: the slide moves it without decoding or painting it again. */
  .carousel-cover img {
    object-fit: cover;
    will-change: transform;
  }
  /* Out of focus a cover steps back under a veil, so the one in focus is the
     lit one. As wide as the photo, so a slide never uncovers it unveiled. */
  .carousel-cover::after {
    content: '';
    background: var(--media-bg);
    opacity: 0.5;
    transition: opacity var(--carousel-move);
  }
  .is-near .carousel-cover::after {
    opacity: 0.28;
  }
  .is-focus .carousel-cover::after {
    opacity: 0;
  }

  /* As wide as the focus ends up, whatever the item's width at the moment: the
     growing item uncovers it and nothing in it moves. Hidden out of focus. */
  .carousel-body {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    box-sizing: border-box;
    /* The row less each shown item's gap, which flex sets aside before sharing the rest. */
    width: calc((100cqw - var(--shown) * var(--carousel-gap)) * var(--focus-share));
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur-fast) var(--ease-out);
  }
  .is-focus .carousel-body {
    opacity: 1;
    pointer-events: auto;
    transition: opacity var(--dur-fade) var(--ease-out) calc(var(--dur-spring) * 0.35);
  }
  .carousel-top,
  .carousel-foot {
    min-width: 0;
    padding: var(--space-sm);
  }
  .carousel-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    background: linear-gradient(
      to bottom,
      color-mix(in srgb, var(--media-bg) 80%, transparent),
      transparent
    );
  }
  .carousel-foot {
    display: grid;
    gap: var(--space-xs);
    padding-top: calc(var(--space-xl) * 2.5);
    background: linear-gradient(
      to top,
      color-mix(in srgb, var(--media-bg) 94%, transparent) 0%,
      color-mix(in srgb, var(--media-bg) 60%, transparent) 55%,
      transparent 100%
    );
  }

  .carousel-name {
    display: -webkit-box;
    margin: 0;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    color: var(--media-text);
    font: 700 var(--fs-lg) / 1.2 var(--mono);
    overflow-wrap: anywhere;
    text-shadow: 0 1px 2px color-mix(in srgb, var(--media-bg) 70%, transparent);
  }
  /* What it holds and how long ago, each in a chip of its own: readable on a
     bright cover as on a dark one. */
  .carousel-facts {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }
  .carousel-fact {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    white-space: nowrap;
  }
  .carousel-fact svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* A chip that does not fit the row is cut, not squeezed. */
  .carousel-strip {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    padding-top: 2px;
    overflow: hidden;
  }
  .carousel-action {
    display: flex;
    justify-content: flex-end;
  }
  .carousel-chip {
    flex: none;
    width: calc(var(--space-xl) * 1.2);
    aspect-ratio: 1;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius);
    background: var(--media-bg);
    cursor: pointer;
    transition:
      transform var(--dur-press) var(--ease-out),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .carousel-chip:hover,
  .carousel-chip:focus-visible {
    outline: none;
    border-color: var(--media-text);
    transform: translateY(-2px);
  }
  .carousel-chip img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .carousel-more {
    color: var(--media-text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    white-space: nowrap;
  }
  .carousel-act {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    margin-left: auto;
    padding: 0;
    border: 1px solid var(--overlay-chip-border);
    border-radius: 50%;
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    cursor: pointer;
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .carousel-act:hover,
  .carousel-act:focus-visible {
    outline: none;
    border-color: var(--media-text);
  }
</style>
