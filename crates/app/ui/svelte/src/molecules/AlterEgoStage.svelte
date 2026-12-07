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
  import { onMount, untrack } from 'svelte';
  import { frameLoop, observeMotion, observeTheme } from '../motion/surface-kit.js';
  import { t } from '../lib/styles-bridge.js';

  // Interactive 3D overview of the photographer's trained styles in three lenses:
  //   bars   — darkroom glass monoliths with real covers and embedded light curve
  //   ridge  — frontal/horizontal Gaussian light bands (clamped yaw + zoom)
  //   nebula — 3D star galaxies with 90% boxed labels (drag to orbit + zoom)
  let {
    items = [],
    personal = null,
    invitation = null,
    hoveredId = null,
    onhover = null,
    onselect = null,
    onpersonal = null,
    ontrain = null,
  } = $props();

  let lens = $state('bars');
  let host = $state(null);
  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  let motionAllowed = $state(true);
  let dragging = $state(false);
  let zoomPct = $state(100);

  let yaw = 0.05;
  let pitch = 0.1;
  let zoom = 1.0;
  let targetYaw = 0.05;
  let targetPitch = 0.1;
  let targetZoom = 1.0;
  let clock = 0;
  let lastPtr = null;
  let monolithHits = [];
  let palette = null;

  const coverImages = new Map();

  function defaultCam(mode) {
    if (mode === 'bars') return { yaw: 0.05, pitch: 0.1, zoom: 1.0 };
    if (mode === 'ridge') return { yaw: 0.0, pitch: 0.24, zoom: 1.0 };
    return { yaw: 0.52, pitch: 0.32, zoom: 1.0 };
  }

  function setLens(next) {
    lens = next;
    const cam = defaultCam(next);
    targetYaw = cam.yaw;
    targetPitch = cam.pitch;
    targetZoom = cam.zoom;
    zoomPct = Math.round(targetZoom * 100);
    if (!motionAllowed) {
      yaw = targetYaw;
      pitch = targetPitch;
      zoom = targetZoom;
      paint();
    } else {
      loop.start();
    }
  }

  function adjustZoom(delta) {
    targetZoom = Math.max(0.75, Math.min(2.2, targetZoom + delta));
    zoomPct = Math.round(targetZoom * 100);
    if (!motionAllowed) {
      zoom = targetZoom;
      paint();
    } else {
      loop.start();
    }
  }

  function resetCamera() {
    const cam = defaultCam(lens);
    targetYaw = cam.yaw;
    targetPitch = cam.pitch;
    targetZoom = cam.zoom;
    zoomPct = 100;
    if (!motionAllowed) {
      yaw = targetYaw;
      pitch = targetPitch;
      zoom = targetZoom;
      paint();
    } else {
      loop.start();
    }
  }

  function readPalette(el) {
    const style = getComputedStyle(el);
    const probe = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    const rgb = (token, fallback) => {
      probe.clearRect(0, 0, 1, 1);
      probe.fillStyle = fallback;
      probe.fillStyle = style.getPropertyValue(token).trim() || fallback;
      probe.fillRect(0, 0, 1, 1);
      return [...probe.getImageData(0, 0, 1, 1).data.slice(0, 3)];
    };
    const hex = (c) => `#${c.map((v) => v.toString(16).padStart(2, '0')).join('')}`;
    const bgInput = rgb('--bg-input', '#08080a');
    const bgElev = rgb('--bg-elevated', '#161619');
    const border = rgb('--border', '#26262a');
    const text = rgb('--text', '#d1d1d6');
    const textBright = rgb('--text-bright', '#eae6e6');
    const textMuted = rgb('--text-muted', '#808085');
    const primary = rgb('--primary', '#e63946');
    const success = rgb('--success', '#5bb8c9');
    const error = rgb('--error', '#f0843c');
    const accents = [
      primary,
      rgb('--accent-blue', '#4ea8de'),
      rgb('--accent-teal', '#54c6a8'),
      rgb('--accent-purple', '#b66cff'),
      rgb('--accent-orange', '#f5a524'),
    ];
    return {
      bgInput,
      bgElev,
      border,
      text,
      textBright,
      textMuted,
      primary,
      success,
      error,
      accents,
      css: {
        bgInput: hex(bgInput),
        bgElev: hex(bgElev),
        textBright: hex(textBright),
        textMuted: hex(textMuted),
        primary: hex(primary),
        success: hex(success),
        error: hex(error),
      },
      mono: style.getPropertyValue('--mono').trim() || 'monospace',
    };
  }

  // Deterministic pseudo-random cloud per style id so nebula points never jump.
  function seededRandom(seedStart) {
    let s = seedStart || 1337;
    return () => {
      s = (s * 16807) % 2147483647;
      return (s - 1) / 2147483646;
    };
  }

  function styleAccent(index) {
    const list = palette?.accents || [[230, 57, 70]];
    return list[index % list.length];
  }

  const nebulaAnchors = $derived.by(() => {
    const count = Math.max(1, items.length);
    return items.map((item, idx) => {
      const a = (idx / count) * Math.PI * 2 - Math.PI * 0.65;
      const rad = count === 1 ? 0.55 : 1.15;
      const y = count <= 2 ? 0.15 : Math.sin(idx * 2.1) * 0.36;
      return { item, idx, pos: [Math.cos(a) * rad, y, Math.sin(a) * rad] };
    });
  });

  const nebulaStars = $derived.by(() => {
    const stars = [];
    const rand = seededRandom(7711 + items.length * 97);
    const gaussRand = () => Math.sqrt(-2 * Math.log(Math.max(1e-6, rand()))) * Math.cos(2 * Math.PI * rand());
    for (const anchor of nebulaAnchors) {
      for (let i = 0; i < 220; i++) {
        stars.push({
          id: anchor.item.id,
          idx: anchor.idx,
          x: anchor.pos[0] + gaussRand() * 0.32,
          y: anchor.pos[1] + gaussRand() * 0.24,
          z: anchor.pos[2] + gaussRand() * 0.32,
          size: 1.0 + rand() * 1.7,
          alpha: 0.35 + rand() * 0.58,
        });
      }
    }
    if (personal) {
      for (let i = 0; i < 80; i++) {
        stars.push({
          id: 'personal',
          idx: -1,
          x: gaussRand() * 0.22,
          y: gaussRand() * 0.22,
          z: gaussRand() * 0.22,
          size: 1.0 + rand() * 1.2,
          alpha: 0.24 + rand() * 0.34,
        });
      }
    }
    return stars;
  });

  // Preload style cover thumbnails for Bars monoliths.
  $effect(() => {
    const urls = [...items.map((item) => item.cover), personal?.cover].filter(Boolean);
    for (const url of urls) {
      if (coverImages.has(url)) continue;
      const img = new Image();
      img.onload = () => paint();
      img.src = url;
      coverImages.set(url, img);
    }
  });

  function project3D(x, y, z, w, h, cyaw, cpitch, dist = 4.6, zScale = 1.0) {
    const cy = Math.cos(cyaw);
    const sy = Math.sin(cyaw);
    const cp = Math.cos(cpitch);
    const sp = Math.sin(cpitch);
    const rx = cy * x + sy * z;
    const rz0 = -sy * x + cy * z;
    const ry = cp * y - sp * rz0;
    const rz = sp * y + cp * rz0 + dist;
    const scale = (Math.min(w, h) * 1.05 * zScale) / Math.max(0.4, rz);
    return { sx: w * 0.5 + rx * scale, sy: h * 0.5 - ry * scale, depth: rz, scale };
  }

  const gauss = (x, mu, sig) => Math.exp(-0.5 * Math.pow((x - mu) / sig, 2));

  function drawBoxedLabel(ctx, x, y, title, sub, accentRgb, dimmed = false) {
    const [ar, ag, ab] = accentRgb;
    const [br, bg, bb] = palette.bgInput;
    const [tr, tg, tb] = palette.textBright;
    ctx.save();
    ctx.font = `700 10px ${palette.mono}`;
    const tw = ctx.measureText(title).width;
    ctx.font = `400 9px ${palette.mono}`;
    const sw = sub ? ctx.measureText(sub).width : 0;
    const bw = Math.max(tw, sw) + 16;
    const bh = sub ? 30 : 20;
    const bx = Math.round(x - bw * 0.5);
    const by = Math.round(y - bh * 0.5);

    ctx.globalAlpha = dimmed ? 0.42 : 1;
    ctx.fillStyle = `rgba(${br}, ${bg}, ${bb}, 0.90)`;
    ctx.strokeStyle = dimmed ? 'rgba(128, 128, 136, 0.35)' : `rgba(${tr}, ${tg}, ${tb}, 0.18)`;
    ctx.lineWidth = 1;
    ctx.beginPath();
    if (ctx.roundRect) ctx.roundRect(bx, by, bw, bh, 3);
    else ctx.rect(bx, by, bw, bh);
    ctx.fill();
    ctx.stroke();

    if (!dimmed) {
      ctx.fillStyle = `rgb(${ar}, ${ag}, ${ab})`;
      ctx.fillRect(bx + 1, by + 1, bw - 2, 1.5);
    }

    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.font = `700 10px ${palette.mono}`;
    ctx.fillStyle = palette.css.textBright;
    ctx.fillText(title, x, sub ? by + 11 : by + bh * 0.5);
    if (sub) {
      ctx.font = `400 9px ${palette.mono}`;
      ctx.fillStyle = `rgb(${ar}, ${ag}, ${ab})`;
      ctx.fillText(sub, x, by + 22);
    }
    ctx.restore();
  }

  function drawBars(ctx, w, h) {
    const [br, bg, bb] = palette.bgInput;
    const [er, eg, eb] = palette.bgElev;
    const bgGrad = ctx.createRadialGradient(w * 0.5, h * 0.58, 16, w * 0.5, h * 0.5, Math.max(w, h) * 0.72);
    bgGrad.addColorStop(0, `rgb(${er}, ${eg}, ${eb})`);
    bgGrad.addColorStop(1, `rgb(${br}, ${bg}, ${bb})`);
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, w, h);

    const pxShift = Math.max(-22, Math.min(22, yaw * 26));
    const floorY = h * 0.76;
    const maxBarH = h * 0.52 * Math.min(1.18, Math.max(0.82, zoom));

    const bench = ctx.createLinearGradient(0, floorY, 0, h);
    bench.addColorStop(0, `rgba(${er}, ${eg}, ${eb}, 0.72)`);
    bench.addColorStop(1, `rgb(${br}, ${bg}, ${bb})`);
    ctx.fillStyle = bench;
    ctx.fillRect(0, floorY, w, h - floorY);
    ctx.strokeStyle = `rgba(${palette.border.join(',')}, 0.85)`;
    ctx.beginPath();
    ctx.moveTo(20, floorY);
    ctx.lineTo(w - 20, floorY);
    ctx.stroke();

    const maxPhotos = Math.max(1, ...items.map((item) => item.photos || 1));
    const cols = items.map((item, idx) => ({
      kind: 'style',
      id: item.id,
      name: item.name,
      sub: item.genre || '',
      cover: item.cover,
      inAuto: item.inAuto,
      locked: item.locked,
      shifts: item.shifts || 0,
      mu: item.light.mean,
      sigma: item.light.std,
      color: styleAccent(idx),
      weight: 0.36 + ((item.photos || 1) / maxPhotos) * 0.58,
    }));

    if (personal) {
      cols.push({
        kind: 'personal',
        id: 'personal',
        name: t('styles.personalBase'),
        sub: t('styles.otherScenes'),
        cover: personal.cover || null,
        inAuto: true,
        locked: personal.locked,
        shifts: personal.shifts || 0,
        mu: 0.5,
        sigma: 0.32,
        color: palette.textMuted,
        weight: 0.36,
      });
    }
    if (invitation) {
      cols.push({
        kind: 'invitation',
        id: 'invitation',
        name: invitation.label,
        sub: t('styles.readyToTrainCount', { count: invitation.count }),
        cover: null,
        inAuto: true,
        locked: false,
        shifts: 0,
        mu: 0.62,
        sigma: 0.16,
        color: palette.textMuted,
        weight: 0.28,
      });
    }

    const gap = cols.length > 5 ? 12 : 18;
    const extraGap = personal || invitation ? 14 : 0;
    const colW = Math.min(144, Math.max(64, (w - 84 - extraGap - gap * Math.max(0, cols.length - 1)) / Math.max(1, cols.length)));
    const totalW = cols.length * colW + Math.max(0, cols.length - 1) * gap + extraGap;
    const startX = (w - totalW) * 0.5 + pxShift * 0.4;
    monolithHits = [];

    cols.forEach((col, idx) => {
      const isStyle = col.kind === 'style';
      const isHov = hoveredId === col.id;
      const dim = Boolean(hoveredId && !isHov);
      const x = startX + idx * (colW + gap) + (idx >= items.length ? extraGap : 0);
      const barH = Math.max(46, col.weight * maxBarH);
      const recess = isStyle && !col.inAuto ? 10 : 0;
      const y = floorY - barH + recess;
      const [r, g, b] = col.color;

      monolithHits.push({ kind: col.kind, id: col.id, x, y: floorY - maxBarH, w: colW, h: maxBarH + 40 });

      ctx.save();
      ctx.globalAlpha = dim ? 0.48 : 1;

      ctx.strokeStyle = isStyle
        ? isHov
          ? `rgba(${palette.textBright.join(',')}, 0.36)`
          : `rgba(${palette.border.join(',')}, 0.9)`
        : `rgba(${r}, ${g}, ${b}, 0.4)`;
      if (!isStyle) ctx.setLineDash([4, 4]);
      ctx.strokeRect(x, floorY - maxBarH, colW, maxBarH);
      ctx.setLineDash([]);

      const img = col.cover ? coverImages.get(col.cover) : null;
      if (img && img.complete && img.naturalWidth > 0) {
        ctx.save();
        ctx.beginPath();
        ctx.rect(x + 1, y + 1, colW - 2, Math.max(1, floorY - y - 1));
        ctx.clip();
        ctx.globalAlpha = (!col.inAuto ? 0.08 : isHov ? 0.52 : 0.36) * (dim ? 0.5 : 1);
        const sc = Math.max(colW / img.naturalWidth, Math.max(1, floorY - y) / img.naturalHeight);
        const iw = img.naturalWidth * sc;
        const ih = img.naturalHeight * sc;
        ctx.drawImage(img, x + (colW - iw) * 0.5, y + (floorY - y - ih) * 0.5, iw, ih);
        ctx.restore();
      }

      const gr = ctx.createLinearGradient(0, y, 0, floorY);
      gr.addColorStop(0, `rgba(${r}, ${g}, ${b}, ${!col.inAuto ? 0.08 : isHov ? 0.45 : 0.25})`);
      gr.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0.05)`);
      ctx.fillStyle = gr;
      ctx.fillRect(x, y, colW, Math.max(1, floorY - y));

      const sideW = cols.length > 5 ? 6 : 9;
      ctx.fillStyle = `rgba(${r}, ${g}, ${b}, ${isHov ? 0.24 : 0.1})`;
      ctx.beginPath();
      ctx.moveTo(x + colW, y);
      ctx.lineTo(x + colW + sideW, y - 6);
      ctx.lineTo(x + colW + sideW, floorY - 6);
      ctx.lineTo(x + colW, floorY);
      ctx.closePath();
      ctx.fill();

      // Clean top light cap: cyan when active shifts exist, otherwise the style's own accent.
      const capRgb = !col.inAuto ? palette.textMuted : isStyle && !col.locked && col.shifts > 0 ? palette.success : col.color;
      ctx.save();
      ctx.fillStyle = `rgb(${capRgb.join(',')})`;
      if (isHov) {
        ctx.shadowColor = `rgb(${capRgb.join(',')})`;
        ctx.shadowBlur = 16;
      }
      ctx.fillRect(x, y, colW, isHov ? 3.5 : 2.5);
      ctx.restore();

      ctx.strokeStyle = !col.inAuto ? `rgba(${palette.border.join(',')}, 0.9)` : isHov ? palette.css.textBright : `rgba(${r}, ${g}, ${b}, 0.55)`;
      ctx.lineWidth = isHov ? 1.5 : 1;
      if (!isStyle) ctx.setLineDash([4, 4]);
      ctx.strokeRect(x, y, colW, Math.max(1, floorY - y));
      ctx.setLineDash([]);

      // Micro light-range Gaussian signature at monolith base.
      const gy0 = floorY - 8;
      ctx.beginPath();
      for (let i = 0; i <= 26; i++) {
        const u = i / 26;
        const gx = x + 6 + u * (colW - 12);
        const gy = gy0 - gauss(u, col.mu, col.sigma) * 18;
        if (i === 0) ctx.moveTo(gx, gy);
        else ctx.lineTo(gx, gy);
      }
      ctx.strokeStyle = `rgba(${r}, ${g}, ${b}, ${isHov ? 1 : 0.72})`;
      ctx.lineWidth = 1.4;
      ctx.stroke();

      const ref = ctx.createLinearGradient(0, floorY, 0, floorY + 38);
      ref.addColorStop(0, `rgba(${r}, ${g}, ${b}, ${isHov ? 0.22 : 0.08})`);
      ref.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0)`);
      ctx.fillStyle = ref;
      ctx.fillRect(x, floorY + 1, colW, 38);

      // Top status label.
      ctx.font = `700 10px ${palette.mono}`;
      ctx.textAlign = 'center';
      ctx.fillStyle =
        col.kind === 'invitation' || col.locked
          ? palette.css.textMuted
          : col.shifts > 0
              ? palette.css.success
              : palette.css.textMuted;
      const topLabel =
        col.kind === 'invitation'
          ? t('styles.trainNew').toUpperCase()
          : col.kind === 'personal'
            ? t('styles.otherScenes').toUpperCase()
            : col.locked
              ? t('styles.locked').toUpperCase()
              : col.shifts > 0
                ? t('styles.shiftsCount', { count: col.shifts }).toUpperCase()
                : col.inAuto
                  ? t('styles.autoOn').toUpperCase()
                  : t('styles.autoOff').toUpperCase();
      ctx.fillText(topLabel, x + colW * 0.5, y - 10);

      // Bottom name + genre.
      const shortName = col.name.length > 14 && cols.length > 4 ? `${col.name.slice(0, 12)}...` : col.name;
      ctx.font = `${isHov ? '700' : '400'} 11px ${palette.mono}`;
      ctx.fillStyle = !col.inAuto ? palette.css.textMuted : palette.css.textBright;
      ctx.fillText(shortName.toUpperCase(), x + colW * 0.5, floorY + 19);
      if (col.sub) {
        ctx.font = `400 9px ${palette.mono}`;
        ctx.fillStyle = palette.css.textMuted;
        ctx.fillText(col.sub.toUpperCase(), x + colW * 0.5, floorY + 32);
      }
      ctx.restore();
    });
  }

  function drawRidge(ctx, w, h) {
    const [br, bg, bb] = palette.bgInput;
    const [er, eg, eb] = palette.bgElev;
    const bgGrad = ctx.createLinearGradient(0, 0, 0, h);
    bgGrad.addColorStop(0, `rgb(${er}, ${eg}, ${eb})`);
    bgGrad.addColorStop(1, `rgb(${br}, ${bg}, ${bb})`);
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, w, h);

    // Strictly horizontal / frontal range so Gaussian bands always read cleanly.
    const cyaw = Math.max(-0.12, Math.min(0.12, yaw));
    const cpitch = Math.max(0.12, Math.min(0.4, pitch));
    const X_SPAN = 2.05;
    const count = Math.max(1, items.length);
    const zSpan = Math.min(1.5, Math.max(0.6, (count - 1) * 0.55));

    ctx.strokeStyle = `rgba(${palette.border.join(',')}, 0.65)`;
    ctx.lineWidth = 1;
    for (let i = 0; i <= 10; i++) {
      const x = -X_SPAN + (i / 10) * X_SPAN * 2;
      const p0 = project3D(x, -0.58, -0.95, w, h, cyaw, cpitch, 4.7, zoom);
      const p1 = project3D(x, -0.58, 0.95, w, h, cyaw, cpitch, 4.7, zoom);
      ctx.beginPath();
      ctx.moveTo(p0.sx, p0.sy);
      ctx.lineTo(p1.sx, p1.sy);
      ctx.stroke();
    }

    const aL = project3D(-X_SPAN, -0.66, 1.08, w, h, cyaw, cpitch, 4.7, zoom);
    const aM = project3D(0, -0.66, 1.08, w, h, cyaw, cpitch, 4.7, zoom);
    const aR = project3D(X_SPAN, -0.66, 1.08, w, h, cyaw, cpitch, 4.7, zoom);
    ctx.font = `700 10px ${palette.mono}`;
    ctx.fillStyle = palette.css.textMuted;
    ctx.textAlign = 'left';
    ctx.fillText(t('styles.stageDarkAxis').toUpperCase(), aL.sx, aL.sy);
    ctx.textAlign = 'center';
    ctx.fillText(t('styles.stageMidAxis').toUpperCase(), aM.sx, aM.sy);
    ctx.textAlign = 'right';
    ctx.fillText(t('styles.stageBrightAxis').toUpperCase(), aR.sx, aR.sy);

    items.forEach((item, idx) => {
      const z = count === 1 ? 0 : -zSpan * 0.5 + (idx / (count - 1)) * zSpan;
      const isHov = hoveredId === item.id;
      const dim = Boolean(hoveredId && !isHov);
      const color = styleAccent(idx);
      const [r, g, b] = color;

      for (let rib = -2; rib <= 2; rib++) {
        const rz = z + rib * 0.04;
        const amp = 1 - Math.abs(rib) * 0.14;
        const pts = [];
        for (let i = 0; i <= 76; i++) {
          const u = i / 76;
          const x = -X_SPAN + u * X_SPAN * 2;
          const y = -0.58 + gauss(u, item.light.mean, item.light.std) * 1.15 * amp;
          pts.push(project3D(x, y, rz, w, h, cyaw, cpitch, 4.7, zoom));
        }
        if (rib === 0) {
          const bL = project3D(-X_SPAN, -0.58, rz, w, h, cyaw, cpitch, 4.7, zoom);
          const bR = project3D(X_SPAN, -0.58, rz, w, h, cyaw, cpitch, 4.7, zoom);
          ctx.beginPath();
          ctx.moveTo(bL.sx, bL.sy);
          for (const p of pts) ctx.lineTo(p.sx, p.sy);
          ctx.lineTo(bR.sx, bR.sy);
          ctx.closePath();
          ctx.fillStyle = `rgba(${r}, ${g}, ${b}, ${dim ? 0.04 : isHov ? 0.3 : 0.14})`;
          ctx.fill();
        }
        ctx.save();
        ctx.beginPath();
        pts.forEach((p, i) => (i === 0 ? ctx.moveTo(p.sx, p.sy) : ctx.lineTo(p.sx, p.sy)));
        ctx.strokeStyle = `rgba(${r}, ${g}, ${b}, ${dim ? 0.16 : rib === 0 ? (isHov ? 1 : 0.85) : 0.25})`;
        ctx.lineWidth = rib === 0 ? (isHov ? 2.5 : 1.7) : 0.9;
        ctx.stroke();
        ctx.restore();
      }
      const peak = project3D(-X_SPAN + item.light.mean * X_SPAN * 2, 0.72, z, w, h, cyaw, cpitch, 4.7, zoom);
      const sub = item.light.evMean !== null ? `${item.light.evMean.toFixed(1)} EV` : item.median || item.genre;
      drawBoxedLabel(ctx, peak.sx, peak.sy, item.name.toUpperCase(), sub, color, dim);
    });
  }

  function drawNebula(ctx, w, h) {
    const [br, bg, bb] = palette.bgInput;
    const [er, eg, eb] = palette.bgElev;
    const bgGrad = ctx.createRadialGradient(w * 0.5, h * 0.46, 10, w * 0.5, h * 0.46, Math.max(w, h) * 0.68);
    bgGrad.addColorStop(0, `rgb(${er}, ${eg}, ${eb})`);
    bgGrad.addColorStop(1, `rgb(${br}, ${bg}, ${bb})`);
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, w, h);

    const cyaw = yaw + (motionAllowed && !dragging ? clock * 0.09 : 0);

    ctx.strokeStyle = `rgba(${palette.textMuted.join(',')}, 0.2)`;
    ctx.lineWidth = 1;
    for (const ry of [0, -0.75]) {
      ctx.beginPath();
      for (let k = 0; k <= 64; k++) {
        const a = (k / 64) * Math.PI * 2;
        const p = project3D(Math.cos(a) * 1.65, ry, Math.sin(a) * 1.65, w, h, cyaw, pitch, 4.7, zoom);
        if (k === 0) ctx.moveTo(p.sx, p.sy);
        else ctx.lineTo(p.sx, p.sy);
      }
      ctx.stroke();
    }

    const projected = nebulaStars
      .map((st) => ({ ...st, ...project3D(st.x, st.y, st.z, w, h, cyaw, pitch, 4.7, zoom) }))
      .sort((a, b) => b.depth - a.depth);
    for (const st of projected) {
      const dim = Boolean(hoveredId && hoveredId !== st.id);
      const [r, g, b] = st.idx < 0 ? palette.textMuted : styleAccent(st.idx);
      ctx.fillStyle = `rgba(${r}, ${g}, ${b}, ${st.alpha * (dim ? 0.16 : 0.92)})`;
      ctx.beginPath();
      ctx.arc(st.sx, st.sy, st.size * (st.scale / 95), 0, Math.PI * 2);
      ctx.fill();
    }

    const labels = nebulaAnchors.map((anchor) => ({
      id: anchor.item.id,
      title: anchor.item.name.toUpperCase(),
      sub: (anchor.item.genre || '').toUpperCase(),
      color: styleAccent(anchor.idx),
      ...project3D(anchor.pos[0], anchor.pos[1] + 0.04, anchor.pos[2], w, h, cyaw, pitch, 4.7, zoom),
    }));
    if (personal) {
      labels.push({
        id: 'personal',
        title: t('styles.personalBase').toUpperCase(),
        sub: t('styles.otherScenes').toUpperCase(),
        color: palette.textMuted,
        ...project3D(0, 0.02, 0, w, h, cyaw, pitch, 4.7, zoom),
      });
    }
    labels.sort((a, b) => b.depth - a.depth);
    for (const node of labels) {
      drawBoxedLabel(ctx, node.sx, node.sy, node.title, node.sub, node.color, Boolean(hoveredId && hoveredId !== node.id));
    }
  }

  function paint() {
    if (!canvas || !host || !width || !height) return;
    palette ??= readPalette(host);
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const cw = Math.max(1, Math.round(width * dpr));
    const ch = Math.max(1, Math.round(height * dpr));
    if (canvas.width !== cw || canvas.height !== ch) {
      canvas.width = cw;
      canvas.height = ch;
    }
    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    if (lens === 'bars') drawBars(ctx, width, height);
    else if (lens === 'ridge') drawRidge(ctx, width, height);
    else drawNebula(ctx, width, height);
  }

  const settled = () =>
    Math.abs(yaw - targetYaw) < 0.001 && Math.abs(pitch - targetPitch) < 0.001 && Math.abs(zoom - targetZoom) < 0.002;

  const loop = frameLoop(
    () => 30,
    (ms) => {
      clock += ms / 1000;
      const k = 1 - Math.exp((-10 * ms) / 1000);
      yaw += (targetYaw - yaw) * k;
      pitch += (targetPitch - pitch) * k;
      zoom += (targetZoom - zoom) * k;
      paint();
      return dragging || lens === 'nebula' || !settled();
    },
  );

  $effect(() => {
    void [width, height, lens, hoveredId, items, personal, invitation, motionAllowed];
    untrack(() => {
      if (!motionAllowed) {
        yaw = targetYaw;
        pitch = targetPitch;
        zoom = targetZoom;
        loop.stop();
        paint();
      } else if (lens === 'nebula' || !settled()) {
        loop.start();
      } else {
        paint();
      }
    });
  });

  function onPointerDown(event) {
    if (event.button !== 0 || event.target.closest('.stage-dock')) return;
    dragging = true;
    lastPtr = { x: event.clientX, y: event.clientY, startX: event.clientX, startY: event.clientY };
    host.setPointerCapture?.(event.pointerId);
    if (motionAllowed) loop.start();
  }

  function onPointerMove(event) {
    if (dragging && lastPtr) {
      const dx = event.clientX - lastPtr.x;
      const dy = event.clientY - lastPtr.y;
      if (lens === 'ridge') {
        targetYaw = Math.max(-0.12, Math.min(0.12, targetYaw + dx * 0.0022));
        targetPitch = Math.max(0.12, Math.min(0.4, targetPitch + dy * 0.004));
      } else {
        targetYaw += dx * 0.008;
        targetPitch = Math.max(-0.1, Math.min(1.05, targetPitch + dy * 0.007));
      }
      lastPtr.x = event.clientX;
      lastPtr.y = event.clientY;
      if (!motionAllowed) {
        yaw = targetYaw;
        pitch = targetPitch;
        paint();
      }
      return;
    }
    if (lens === 'bars' && canvas) {
      const rect = canvas.getBoundingClientRect();
      const mx = event.clientX - rect.left;
      const my = event.clientY - rect.top;
      const hit = monolithHits.find((b) => mx >= b.x && mx <= b.x + b.w && my >= b.y && my <= b.y + b.h);
      const nextHover = hit ? hit.id : null;
      if (nextHover !== hoveredId) onhover?.(nextHover);
      if (motionAllowed) {
        targetYaw = 0.05 + (mx / Math.max(1, rect.width) - 0.5) * 0.26;
        loop.start();
      }
    }
  }

  function onPointerUp(event) {
    if (dragging && lastPtr && lens === 'bars') {
      const moved = Math.hypot(event.clientX - lastPtr.startX, event.clientY - lastPtr.startY);
      if (moved < 5 && hoveredId) {
        if (hoveredId === 'personal') onpersonal?.();
        else if (hoveredId === 'invitation') ontrain?.();
        else onselect?.(hoveredId);
      }
    }
    dragging = false;
    lastPtr = null;
  }

  function onWheel(event) {
    event.preventDefault();
    adjustZoom(event.deltaY < 0 ? 0.14 : -0.14);
  }

  onMount(() => {
    const resize = new ResizeObserver(([entry]) => {
      width = entry.contentRect.width;
      height = entry.contentRect.height;
    });
    resize.observe(host);
    const unmotion = observeMotion((allowed) => (motionAllowed = allowed));
    const untheme = observeTheme(() => {
      palette = null;
      paint();
    });
    return () => {
      resize.disconnect();
      unmotion();
      untheme();
      loop.stop();
    };
  });

  const stageTitle = $derived(
    lens === 'bars'
      ? t('styles.stageBarsTitle')
      : lens === 'ridge'
        ? t('styles.stageRidgeTitle')
        : t('styles.stageNebulaTitle'),
  );
</script>

<section class="ae-stage">
  <header class="ae-stage-head">
    <h4>{stageTitle}</h4>
  </header>

  <div
    class="ae-stage-host"
    class:dragging
    bind:this={host}
    role="application"
    aria-label={stageTitle}
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={() => (dragging = false)}
    onpointerleave={() => !dragging && onhover?.(null)}
    onwheel={onWheel}
    ondblclick={resetCamera}
  >
    <canvas bind:this={canvas} aria-hidden="true"></canvas>

    <div class="stage-dock stage-lenses" role="group" aria-label={t('styles.smartAlterEgo')}>
      <button type="button" class="lens-btn" class:active={lens === 'bars'} onclick={() => setLens('bars')}>
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <rect x="2" y="6" width="3" height="8" fill="none" stroke="currentColor" stroke-width="1.4" />
          <rect x="6.5" y="2.5" width="3" height="11.5" fill="none" stroke="currentColor" stroke-width="1.4" />
          <rect x="11" y="8" width="3" height="6" fill="none" stroke="currentColor" stroke-width="1.4" />
        </svg>
        <span>{t('styles.lensBars')}</span>
      </button>
      <button type="button" class="lens-btn" class:active={lens === 'ridge'} onclick={() => setLens('ridge')}>
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M1.5 11.5 Q5 4 8 8.5 T14.5 11.5" fill="none" stroke="currentColor" stroke-width="1.4" />
          <path d="M1.5 8.5 Q5.5 2 9 6.5 T14.5 8.5" fill="none" stroke="currentColor" stroke-width="1.2" opacity="0.5" />
        </svg>
        <span>{t('styles.lensRidge')}</span>
      </button>
      <button type="button" class="lens-btn" class:active={lens === 'nebula'} onclick={() => setLens('nebula')}>
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <circle cx="5" cy="6" r="1.4" fill="currentColor" />
          <circle cx="11" cy="5" r="1.2" fill="currentColor" />
          <circle cx="8" cy="10.5" r="1.5" fill="currentColor" />
        </svg>
        <span>{t('styles.lensNebula')}</span>
      </button>
    </div>

    <div class="stage-dock stage-zoom" role="group" aria-label={t('styles.zoomReset')}>
      <button type="button" onclick={() => adjustZoom(-0.2)} aria-label="-">-</button>
      <span>{zoomPct}%</span>
      <button type="button" onclick={() => adjustZoom(0.2)} aria-label="+">+</button>
      <button type="button" onclick={resetCamera}>{t('styles.zoomReset')}</button>
    </div>
  </div>
</section>

<style>
  .ae-stage {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
    overflow: hidden;
  }

  .ae-stage-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-xs) var(--space-sm);
    border-bottom: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .ae-stage-head h4 {
    margin: 0;
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .ae-stage-host {
    position: relative;
    flex: 1;
    min-height: calc(var(--space-xl) * 9);
    cursor: grab;
    touch-action: none;
    user-select: none;
  }

  .ae-stage-host.dragging {
    cursor: grabbing;
  }

  .ae-stage-host canvas {
    display: block;
    width: 100%;
    height: 100%;
  }

  .stage-dock {
    position: absolute;
    bottom: var(--space-sm);
    z-index: 2;
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  .stage-lenses {
    left: var(--space-sm);
  }

  .stage-zoom {
    right: var(--space-sm);
  }

  .lens-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
  }

  .lens-btn:hover {
    color: var(--text-bright);
  }

  .lens-btn.active {
    border-color: var(--primary-border);
    background: var(--primary-bg);
    color: var(--text-bright);
  }

  .lens-btn.active svg {
    color: var(--primary);
  }

  .stage-zoom button {
    padding: var(--space-3xs) var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    text-transform: uppercase;
    cursor: pointer;
  }

  .stage-zoom button:hover {
    background: var(--surface-hover);
    color: var(--text-bright);
  }

  .stage-zoom span {
    padding: 0 var(--space-3xs);
    color: var(--text);
    font: 400 var(--fs-3xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }
</style>
