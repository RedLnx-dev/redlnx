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

export function createSidebarLayout({ getLayout, getState, specs, onSettle }) {
  let resizeDepth = 0;
  let settleTimer = null;

  function collapsedWidth() {
    return 0;
  }

  function currentTrack(side) {
    const layout = getLayout();
    const state = getState();
    if (state[`${side}Collapsed`]) return collapsedWidth();
    const variable = side === 'left' ? '--me-left-width' : '--me-right-width';
    return Number.parseFloat(layout?.style.getPropertyValue(variable)) || state[`${side}Width`];
  }

  function max(side) {
    const layout = getLayout();
    const spec = specs[side];
    if (!layout) return spec.maxWidth;
    const other = side === 'left' ? currentTrack('right') : currentTrack('left');
    const centerBudget = layout.clientWidth * 0.5 - other;
    return Math.max(spec.minWidth, Math.min(spec.maxWidth, Math.floor(centerBudget)));
  }

  function apply() {
    const layout = getLayout();
    if (!layout || resizeDepth > 0) return;
    const state = getState();
    let left = state.leftWidth;
    let right = state.rightWidth;
    const rightMin = state.rightMinWidth ?? specs.right.minWidth;
    const budget = state.maxBudget ?? 0.5;
    let excess =
      (state.leftCollapsed ? collapsedWidth() : left) +
      (state.rightCollapsed ? collapsedWidth() : right) -
      layout.clientWidth * budget;
    if (excess > 0 && !state.rightCollapsed) {
      const shrink = Math.min(excess, Math.max(0, right - rightMin));
      right -= shrink;
      excess -= shrink;
    }
    if (excess > 0 && !state.leftCollapsed) {
      left -= Math.min(excess, Math.max(0, left - specs.left.minWidth));
    }
    layout.style.setProperty('--me-left-width', `${Math.round(left)}px`);
    layout.style.setProperty('--me-right-width', `${Math.round(right)}px`);
  }

  function settle() {
    clearTimeout(settleTimer);
    settleTimer = setTimeout(onSettle, 140);
  }

  function begin() {
    resizeDepth += 1;
    clearTimeout(settleTimer);
  }

  function end() {
    resizeDepth = Math.max(0, resizeDepth - 1);
    settle();
  }

  function watch(node) {
    const observer = new ResizeObserver(() => {
      if (resizeDepth > 0) return;
      apply();
      settle();
    });
    observer.observe(node);
    return {
      destroy() {
        observer.disconnect();
        clearTimeout(settleTimer);
      },
    };
  }

  return { apply, begin, end, max, watch };
}
