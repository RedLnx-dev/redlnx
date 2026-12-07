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

const EDGE = 8;
const GAP = 8;

export function placeFloating(anchor, layer, placement = 'top') {
  const target = anchor?.getBoundingClientRect();
  const box = layer?.getBoundingClientRect();
  if (!target || !box) return;

  let left = target.left + (target.width - box.width) / 2;
  let top = target.top - box.height - GAP;

  if (placement === 'bottom' || placement === 'bottom-start') {
    top = target.bottom + GAP;
    if (placement === 'bottom-start') {
      left = target.left;
      if (top + box.height > window.innerHeight - EDGE && target.top > window.innerHeight - target.bottom) {
        top = target.top - box.height - GAP;
      }
    }
  }
  else if (placement === 'left') {
    left = target.left - box.width - GAP;
    top = target.top + (target.height - box.height) / 2;
  } else if (placement === 'right') {
    left = target.right + GAP;
    top = target.top + (target.height - box.height) / 2;
  } else if (placement === 'right-end') {
    left = target.right + GAP;
    top = target.bottom - box.height;
  }

  left = Math.max(EDGE, Math.min(left, window.innerWidth - box.width - EDGE));
  top = Math.max(EDGE, Math.min(top, window.innerHeight - box.height - EDGE));
  layer.style.left = `${Math.round(left)}px`;
  layer.style.top = `${Math.round(top)}px`;
}

export function watchFloating(anchor, layer, placement) {
  const update = () => placeFloating(anchor, layer, placement);
  const frame = requestAnimationFrame(update);
  const observer = new ResizeObserver(update);
  observer.observe(anchor);
  observer.observe(layer);
  window.addEventListener('resize', update);
  window.addEventListener('scroll', update, true);
  return () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    window.removeEventListener('resize', update);
    window.removeEventListener('scroll', update, true);
  };
}
