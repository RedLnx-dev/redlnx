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

// Pre-paint boot for the main window and the launcher: stamp the persisted
// theme, variant and contrast/colorblind choices (localStorage mirror of the
// runtime settings) on <html> before first paint, so no window flashes the
// default theme. OS prefers-contrast seeds the default until the user picks.
// features/appearance.js adds the computed personal-theme values after load.
(function () {
  var LEGACY_THEMES = { dark: 'carbon', light: 'carbon-light', default: 'carbon', paper: 'carbon-light',
    mist: 'darkroom-light', black: 'mono-light', white: 'mono', fatpuccino: 'carbon' };
  var THEME_INPUTS = ['--bg', '--bg-elevated', '--border', '--text', '--text-muted', '--primary', '--success', '--warning', '--error'];
  try {
    var root = document.documentElement;
    var settings = JSON.parse(localStorage.getItem('redlnx.settings.v1') || 'null');
    var theme = String((settings && settings.theme) || 'carbon').trim().toLowerCase();
    theme = LEGACY_THEMES[theme] || theme;
    var light = /-light$/.test(theme);
    var id = light ? theme.slice(0, -'-light'.length) : theme;
    root.setAttribute('data-theme', id);
    root.setAttribute('data-scheme', light ? 'light' : 'dark');
    if (id === 'custom') {
      var appearance = JSON.parse(localStorage.getItem('redlnx.appearance') || 'null');
      var values = appearance && appearance.theme && appearance.theme[light ? 'light' : 'dark'];
      root.style.setProperty('color-scheme', light ? 'light' : 'dark');
      for (var i = 0; values && i < THEME_INPUTS.length; i += 1) {
        if (/^#[0-9a-f]{6}$/i.test(values[THEME_INPUTS[i]] || '')) root.style.setProperty(THEME_INPUTS[i], values[THEME_INPUTS[i]]);
      }
    }
  } catch (e) {
    void e;
  }
  try {
    var contrast = localStorage.getItem('redlnx.a11y.contrastHigh');
    if (
      contrast === null &&
      window.matchMedia &&
      window.matchMedia('(prefers-contrast: more)').matches
    ) {
      contrast = '1';
    }
    if (contrast === '1') document.documentElement.setAttribute('data-a11y-contrast', 'high');
    if (localStorage.getItem('redlnx.a11y.colorblind') === '1') {
      document.documentElement.setAttribute('data-a11y-colorblind', 'on');
    }
    document.documentElement.setAttribute(
      'data-motion',
      localStorage.getItem('redlnx.ui.motion.enabled') === '0' ? 'off' : 'on'
    );
  } catch (e) {
    void e;
  }
})();
