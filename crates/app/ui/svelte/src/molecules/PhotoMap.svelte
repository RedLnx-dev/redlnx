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
  import { onDestroy } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import { t, getLanguage } from '../lib/library-bridge.js';
  import { acquireMapLibre } from '../lib/photo-map-runtime.js';
  import { photoMapStyle } from '../lib/photo-map-style.js';
  import { pointFeatures, trackFeatures, displayBounds, geometryBounds } from '../lib/photo-map-data.js';
  import { dndTarget, libraryDrag } from '../lib/library/library-dnd.svelte.js';
  import { MAP_DROP_KEY } from '../lib/library/map-placement.svelte.js';

  const GLOBE_KEY = 'redlnx.map.globe';
  const PIN_SVG = '<svg viewBox="0 0 28 38" width="28" height="38" aria-hidden="true"><path d="M14 1C7 1 1.5 6.5 1.5 13.4 1.5 22.6 14 37 14 37s12.5-14.4 12.5-23.6C26.5 6.5 21 1 14 1z" fill="currentColor"/><circle cx="14" cy="13.5" r="4.6" class="placement-pin-eye"/></svg>';

  // Placement: `droppable` takes library drags, `pin` shows the chosen point
  // (dragging it calls `onpinmove`), `pins` the waiting ones (`onpinsmove`
  // with their index), `picking` turns a click into `onpick`, and a
  // right-click reports its point to `oncontext`.
  let {
    points = [], segments = [], initialBounds = null, allowOnlineMaps = false,
    active = true, compact = false, coverUrl = null, onviewport, onselect, oncluster, onprivacy, actions, children,
    droppable = false, pin = null, pins = [], picking = false, onpick, onpinmove, onpinsmove, oncontext,
  } = $props();
  let host = $state(null);
  let map = $state.raw(null);
  let loaded = $state(false);
  let error = $state('');
  let retry = $state(0);
  // Online tiles unreachable before any was drawn: the bundled map serves.
  let offlineFallback = $state(false);
  let themeRevision = $state(0);
  let globe = $state(localStorage.getItem(GLOBE_KEY) !== 'false');
  let darkTheme = $state(true);
  let camera = null;
  let fittedBoundsKey = '';
  let palette = null;
  let renderedPoints = null;
  let renderedSegments = null;
  let coverImages = new Set();
  let maplib = null;
  let marker = null;
  let stagedMarkers = [];

  function pinElement(staged = false) {
    const element = document.createElement('div');
    element.className = staged ? 'placement-pin staged' : 'placement-pin';
    element.innerHTML = PIN_SVG;
    return element;
  }

  const coordinatesOf = (lngLat) => {
    const { lat, lng } = lngLat.wrap();
    return Number.isFinite(lat) && Number.isFinite(lng) ? { latitude: lat, longitude: lng } : null;
  };

  /// Centres a found place at a town's scale.
  export function focus(place) {
    if (map && place) map.easeTo({ center: [place.longitude, place.latitude], zoom: 13, duration: 0 });
  }

  /// The map coordinates under a client point, or null outside the map.
  export function locate(clientX, clientY) {
    if (!map || !host) return null;
    const rect = host.getBoundingClientRect();
    if (clientX < rect.left || clientX > rect.right || clientY < rect.top || clientY > rect.bottom) return null;
    return coordinatesOf(map.unproject([clientX - rect.left, clientY - rect.top]));
  }

  const colors = () => {
    if (palette) return palette;
    const style = getComputedStyle(host);
    const value = (name) => style.getPropertyValue(name).trim();
    const canvas = document.createElement('canvas');
    canvas.width = 1;
    canvas.height = 1;
    const context = canvas.getContext('2d');
    const rgb = (name) => {
      context.clearRect(0, 0, 1, 1);
      context.fillStyle = value(name);
      context.fillRect(0, 0, 1, 1);
      const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
      return [red, green, blue, alpha / 255];
    };
    const css = ([red, green, blue, alpha]) => `rgba(${red},${green},${blue},${alpha})`;
    const mix = (from, to, amount) => from.map((channel, index) => (index < 3 ? Math.round(channel + (to[index] - channel) * amount) : channel));
    const [red, green, blue] = rgb('--bg');
    const dark = 0.2126 * red + 0.7152 * green + 0.0722 * blue < 128;
    darkTheme = dark;
    const land = rgb('--bg-elevated');
    const muted = rgb('--text-muted');
    const language = String(getLanguage() || 'en').split('-')[0];
    palette = {
      land: css(land),
      water: css(mix(rgb(dark ? '--bg-input' : '--bg-subtle'), rgb('--accent-blue'), dark ? 0.08 : 0.22)),
      building: css(mix(land, muted, 0.08)),
      roadMinor: css(mix(land, muted, 0.18)),
      roadMajor: css(mix(land, muted, 0.32)),
      boundary: css(mix(land, muted, 0.45)),
      label: css(muted),
      labelStrong: css(rgb('--text')),
      accent: css(rgb('--primary')),
      font: value('--mono'),
      name: ['coalesce', ['get', `name:${language}`], ['get', 'name:latin'], ['get', 'name']],
    };
    return palette;
  };

  const coverImageId = (point) => `photo-cover-${point.coverId}-${point.count >= 100 ? '100+' : String(point.count || 1)}`;

  function updatePoints() {
    if (!map || !loaded || renderedPoints === points) return;
    map.getSource('photos')?.setData(pointFeatures(points));
    renderedPoints = points;
    // Thumbnail sprites are per photo; keep only those the current markers use.
    const wanted = new Set(points.filter((point) => point.coverId).map(coverImageId));
    for (const id of coverImages) if (!wanted.has(id) && map.hasImage(id)) map.removeImage(id);
    coverImages = new Set([...coverImages].filter((id) => wanted.has(id)));
  }

  function updateTracks() {
    if (!map || !loaded || renderedSegments === segments) return;
    map.getSource('tracks')?.setData(trackFeatures(segments));
    renderedSegments = segments;
  }

  function viewport() {
    if (!map) return;
    const bounds = map.getBounds();
    const west = bounds.getWest();
    const east = bounds.getEast();
    const normalize = (longitude) => ((longitude + 180) % 360 + 360) % 360 - 180;
    onviewport?.(east - west >= 360
      ? [-180, Math.max(-90, bounds.getSouth()), 180, Math.min(90, bounds.getNorth())]
      : [normalize(west), Math.max(-90, bounds.getSouth()), normalize(east), Math.min(90, bounds.getNorth())], map.getZoom());
  }

  function fit() {
    const bounds = displayBounds(initialBounds);
    if (map && bounds) map.fitBounds(bounds, { padding: 45, maxZoom: 15, duration: 0 });
  }

  function toggleGlobe() {
    globe = !globe;
    localStorage.setItem(GLOBE_KEY, String(globe));
    map?.setProjection({ type: globe ? 'globe' : 'mercator' });
  }

  function drawBadge(context, label, x, y) {
    const theme = colors();
    context.font = `bold 18px ${theme.font}`;
    const width = Math.max(30, context.measureText(label).width + 14);
    context.fillStyle = theme.accent;
    context.beginPath();
    context.roundRect(x - width / 2, y - 15, width, 30, 15);
    context.fill();
    context.fillStyle = theme.water;
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillText(label, x, y + 1);
  }

  function coverSprite(image, label) {
    const theme = colors();
    const canvas = document.createElement('canvas');
    canvas.width = 112;
    canvas.height = 112;
    const context = canvas.getContext('2d');
    context.fillStyle = theme.accent;
    context.beginPath();
    context.arc(48, 64, 46, 0, Math.PI * 2);
    context.fill();
    context.save();
    context.beginPath();
    context.arc(48, 64, 42, 0, Math.PI * 2);
    context.clip();
    if (image) {
      const side = Math.min(image.naturalWidth, image.naturalHeight);
      context.drawImage(image, (image.naturalWidth - side) / 2, (image.naturalHeight - side) / 2, side, side, 6, 22, 84, 84);
    } else {
      context.fillStyle = theme.land;
      context.fillRect(6, 22, 84, 84);
    }
    context.restore();
    if (label !== '1') drawBadge(context, label, 84, 22);
    return context.getImageData(0, 0, 112, 112);
  }

  function coverImage(instance, id) {
    const match = /^photo-cover-(.+)-(\d+\+?)$/.exec(id);
    if (!match || instance.hasImage(id)) return;
    const [, photoId, label] = match;
    // MapLibre needs the sprite now; the thumbnail replaces it when decoded.
    instance.addImage(id, coverSprite(null, label), { pixelRatio: 2 });
    coverImages = new Set([...coverImages, id]);
    void (async () => {
      const url = await coverUrl?.(photoId);
      if (!url || instance !== map || !instance.hasImage(id)) return;
      const image = new Image();
      image.src = url;
      await image.decode();
      if (instance === map && instance.hasImage(id)) instance.updateImage(id, coverSprite(image, label));
    })().catch(() => {});
  }

  function countImage(instance, id) {
    if (id.startsWith('photo-cover-')) return coverImage(instance, id);
    const match = /^photo-count-(\d+)$/.exec(id);
    if (!match || instance.hasImage(id)) return;
    const count = Number(match[1]);
    const theme = colors();
    const canvas = document.createElement('canvas');
    canvas.width = 72;
    canvas.height = 72;
    const context = canvas.getContext('2d');
    context.fillStyle = theme.accent;
    context.beginPath();
    context.arc(36, 36, count > 1 ? 32 : 12, 0, Math.PI * 2);
    context.fill();
    if (count > 1) {
      context.fillStyle = theme.water;
      context.font = `bold 22px ${theme.font}`;
      context.textAlign = 'center';
      context.textBaseline = 'middle';
      context.fillText(count === 100 ? '100+' : String(count), 36, 36);
    }
    instance.addImage(id, context.getImageData(0, 0, 72, 72), { pixelRatio: 2 });
  }

  async function selectPoint(event, instance) {
    const feature = event.features?.[0];
    if (!feature || instance !== map || picking) return;
    const properties = feature.properties;
    const center = feature.geometry.coordinates;
    try {
      const parse = (bounds) => (typeof bounds === 'string' ? JSON.parse(bounds) : bounds);
      if (properties.cluster && oncluster) {
        const leaves = await instance.getSource('photos').getClusterLeaves(properties.cluster_id, Infinity);
        if (instance !== map) return;
        const corners = leaves.map((leaf) => parse(leaf.properties.bounds)).filter(Boolean)
          .flatMap(([west, south, east, north]) => [{ longitude: west, latitude: south }, { longitude: east, latitude: north }]);
        const bounds = geometryBounds(corners, []);
        if (bounds) oncluster({ bounds, count: properties.photo_count });
      } else if (properties.cluster) {
        const expansion = await instance.getSource('photos').getClusterExpansionZoom(properties.cluster_id);
        if (instance !== map) return;
        instance.easeTo({ center, zoom: Math.min(expansion, 20), duration: 0 });
      } else if (Number(properties.count) > 1) {
        const bounds = parse(properties.bounds);
        if (bounds && oncluster) oncluster({ bounds, count: properties.count });
        else if (bounds) instance.fitBounds(displayBounds(bounds), { padding: 50, maxZoom: 20, duration: 0 });
      } else if (properties.photoId) onselect?.(properties.photoId);
    } catch (failure) {
      if (instance === map) error = String(failure);
    }
  }

  $effect(() => {
    if (!active || !host) return;
    const online = allowOnlineMaps && !offlineFallback;
    void retry;
    void themeRevision;
    palette = null;
    let disposed = false;
    let instance;
    let release;
    let resize;
    loaded = false;
    error = '';
    void (async () => {
      try {
        const acquired = await acquireMapLibre();
        release = acquired.release;
        if (disposed) { release(); return; }
        const library = acquired.library;
        maplib = library;
        instance = new library.Map({ container: host, style: photoMapStyle(colors(), online, globe), center: camera?.center || [0, 20], zoom: camera?.zoom ?? 1, maxZoom: 20, attributionControl: false, renderWorldCopies: true });
        map = instance;
        instance.addControl(new library.AttributionControl({ compact }), 'bottom-right');
        if (!compact) {
          instance.addControl(new library.NavigationControl({ showZoom: false, visualizePitch: true }), 'top-left');
          instance.addControl(new library.ScaleControl({ unit: 'metric' }), 'bottom-left');
        }
        instance.on('styleimagemissing', (event) => countImage(instance, event.id));
        let tilesDrawn = false;
        instance.on('sourcedata', (event) => { if (event.sourceId === 'openmaptiles' && event.tile) tilesDrawn = true; });
        instance.on('error', (event) => {
          if (disposed) return;
          if (online && !tilesDrawn) {
            offlineFallback = true;
            return;
          }
          error = t('catalog.mapError', { error: String(event.error?.message || event.error) });
          // A tile failing on a drawn map: the message stays until the map settles.
          if (loaded) instance.once('idle', () => { if (!disposed) error = ''; });
        });
        instance.on('moveend', viewport);
        instance.on('click', (event) => {
          const at = picking && coordinatesOf(event.lngLat);
          if (at) onpick?.(at);
        });
        instance.on('contextmenu', (event) => {
          const at = coordinatesOf(event.lngLat);
          if (at && oncontext) {
            event.preventDefault();
            oncontext(event.originalEvent, at);
          }
        });
        instance.on('load', () => {
          if (disposed) return;
          instance.addSource('photos', { type: 'geojson', data: pointFeatures(points), cluster: true, clusterRadius: 35, clusterMaxZoom: 17, clusterProperties: { photo_count: ['+', ['get', 'count']] } });
          instance.addSource('tracks', { type: 'geojson', data: trackFeatures(segments) });
          renderedPoints = points;
          renderedSegments = segments;
          instance.addLayer({ id: 'tracks', type: 'line', source: 'tracks', paint: { 'line-color': colors().accent, 'line-width': 2 } });
          // At most 100 local count sprites, plus one thumbnail sprite per visible marker.
          const countIcon = ['concat', 'photo-count-', ['to-string', ['min', 100, ['coalesce', ['get', 'photo_count'], ['get', 'count'], 1]]]];
          const coverIcon = ['concat', 'photo-cover-', ['get', 'coverId'], '-', ['case', ['>=', ['get', 'count'], 100], '100+', ['to-string', ['get', 'count']]]];
          const hasCover = ['all', ['!', ['has', 'point_count']], ['!=', ['get', 'coverId'], '']];
          instance.addLayer({ id: 'photos', type: 'symbol', source: 'photos', layout: { 'icon-image': coverUrl ? ['case', hasCover, coverIcon, countIcon] : countIcon, 'icon-allow-overlap': true, 'symbol-sort-key': ['coalesce', ['get', 'photo_count'], ['get', 'count'], 1] } });
          instance.on('click', 'photos', (event) => void selectPoint(event, instance));
          instance.on('mouseenter', 'photos', () => { if (!picking) instance.getCanvas().style.cursor = 'pointer'; });
          instance.on('mouseleave', 'photos', () => { instance.getCanvas().style.cursor = ''; });
          loaded = true;
          if (camera || !initialBounds) viewport();
        });
        resize = new ResizeObserver(() => instance.resize());
        resize.observe(host);
      } catch (failure) {
        if (!disposed) error = t('catalog.mapError', { error: String(failure) });
        release?.();
      }
    })();
    return () => {
      disposed = true;
      resize?.disconnect();
      if (instance) {
        camera = { center: instance.getCenter(), zoom: instance.getZoom() };
        instance.remove();
      }
      map = null;
      marker = null;
      loaded = false;
      coverImages = new Set();
      renderedPoints = null;
      renderedSegments = null;
      release?.();
    };
  });

  // The pin follows `pin`; the user drags it to refine the point.
  $effect(() => {
    const target = pin;
    if (!map || !loaded || !maplib) return;
    if (!target) {
      marker?.remove();
      marker = null;
      return;
    }
    if (!marker) {
      const element = pinElement();
      const created = new maplib.Marker({ element, anchor: 'bottom', draggable: true });
      created.on('dragend', () => {
        const at = coordinatesOf(created.getLngLat());
        if (at) onpinmove?.(at);
      });
      marker = created.setLngLat([target.longitude, target.latitude]).addTo(map);
    } else {
      marker.setLngLat([target.longitude, target.latitude]);
    }
  });

  // Pins already dropped and waiting to be placed with the current one; each
  // can still be dragged to refine it.
  $effect(() => {
    const waiting = pins;
    if (!map || !loaded || !maplib) return;
    stagedMarkers = waiting.map((point, index) => {
      const staged = new maplib.Marker({ element: pinElement(true), anchor: 'bottom', draggable: true });
      staged.on('dragend', () => {
        const at = coordinatesOf(staged.getLngLat());
        if (at) onpinsmove?.(index, at);
      });
      return staged.setLngLat([point.longitude, point.latitude]).addTo(map);
    });
    return () => {
      stagedMarkers.forEach((staged) => staged.remove());
      stagedMarkers = [];
    };
  });

  $effect(() => { void points; if (loaded) updatePoints(); });
  $effect(() => { void segments; if (loaded) updateTracks(); });
  $effect(() => {
    const key = JSON.stringify(initialBounds);
    if (loaded && key !== fittedBoundsKey) {
      fittedBoundsKey = key;
      fit();
    }
  });
  const themeObserver = new MutationObserver(() => { themeRevision += 1; });
  themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-scheme', 'data-a11y-contrast', 'data-a11y-colorblind'] });
  onDestroy(() => themeObserver.disconnect());
</script>

<div
  class="photo-map"
  class:compact
  class:dark={darkTheme}
  class:picking
  class:drop-over={droppable && libraryDrag.overKey === MAP_DROP_KEY}
>
  {#if !compact}
    <div class="toolbar">
      <span>{t(allowOnlineMaps && !offlineFallback ? 'catalog.mapOnline' : 'catalog.mapOffline')}</span>
      <div class="actions">
        {@render actions?.()}
        <Button variant="ghost" size="sm" disabled={!loaded} aria-label={t('catalog.zoomOut')} onclick={() => map?.zoomOut({ duration: 0 })}><MenuIcon name="zoom-out" size={16} /></Button>
        <Button variant="ghost" size="sm" disabled={!loaded} aria-label={t('catalog.zoomIn')} onclick={() => map?.zoomIn({ duration: 0 })}><MenuIcon name="zoom-in" size={16} /></Button>
        <Button variant="ghost" size="sm" disabled={!loaded} aria-pressed={globe} onclick={toggleGlobe}>{t('catalog.mapGlobe')}</Button>
        <Button variant="ghost" size="sm" disabled={!loaded || !initialBounds} onclick={fit}>{t('catalog.mapFit')}</Button>
        {#if onprivacy}<Button variant="ghost" size="sm" onclick={onprivacy}>{t('settings.navPrivacy')}</Button>{/if}
      </div>
    </div>
  {/if}
  <div
    class="canvas"
    bind:this={host}
    aria-label={t('catalog.viewMap')}
    role="region"
    use:dndTarget={droppable ? { key: MAP_DROP_KEY, label: t('catalog.viewMap') } : null}
  ></div>
  {@render children?.()}
  {#if !loaded && !error}<p class="state" role="status">{t('catalog.mapLoading')}</p>{/if}
  {#if error}<div class="state error" role="alert"><span>{error}</span><Button variant="ghost" size="sm" onclick={() => { offlineFallback = false; retry += 1; }}>{t('catalog.mapRetry')}</Button></div>{/if}
</div>

<style>
  .photo-map { display: flex; flex: 1; flex-direction: column; min-height: 0; height: 100%; position: relative; border: 1px solid var(--border); }
  .toolbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-xs); padding: var(--space-xs); background: var(--bg-elevated); color: var(--text-muted); font: var(--fs-2xs) / 1 var(--mono); }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-3xs); }
  .canvas { flex: 1; min-height: 0; background: var(--bg); }
  .state { position: absolute; bottom: var(--space-xl); left: var(--space-sm); right: var(--space-sm); display: flex; align-items: center; justify-content: space-between; margin: 0; padding: var(--space-xs); background: var(--bg-elevated); color: var(--text-muted); font: var(--fs-xs) / 1.5 var(--mono); }
  .compact .state { bottom: var(--space-xs); }
  .error { color: var(--error); }
  .drop-over .canvas { outline: 2px solid var(--primary); outline-offset: -2px; }
  .picking .canvas :global(.maplibregl-canvas) { cursor: crosshair; }
  .photo-map :global(.placement-pin) { color: var(--primary); cursor: grab; filter: drop-shadow(0 2px 3px color-mix(in srgb, var(--shadow-ink) 50%, transparent)); }
  .photo-map :global(.placement-pin:active) { cursor: grabbing; }
  .photo-map :global(.placement-pin.staged) { opacity: 0.7; }
  .photo-map :global(.placement-pin-eye) { fill: var(--bg); }
  .photo-map :global(.maplibregl-ctrl-attrib),
  .photo-map :global(.maplibregl-ctrl-scale) { background: var(--bg-elevated); color: var(--text-muted); font: var(--fs-2xs) / 1.5 var(--mono); border: 1px solid var(--border); border-radius: 0; }
  .photo-map :global(.maplibregl-ctrl-scale) { border-top: 0; }
  .photo-map :global(.maplibregl-ctrl-attrib a) { color: var(--primary); }
  .photo-map :global(.maplibregl-ctrl-group) { background: var(--bg-elevated); border: 1px solid var(--border); border-radius: 0; box-shadow: none; }
  .dark :global(.maplibregl-ctrl-compass .maplibregl-ctrl-icon) { filter: invert(1) brightness(0.8); }
</style>
