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

// Physical geometry of the keyboard the map draws: rows of keys with the
// registry's own `code`, a width in units, and the legend printed on the cap.
// The registry is code-based, so this is the ANSI physical arrangement,
// whatever the language layout. Legends are hardware markings, not i18n keys.
// No numeric keypad: no action binds to it (NumpadAdd/NumpadSubtract are
// aliases of + and -).

const KEY = (code, label, width = 1) => ({ code, label, width });
const GAP = (width) => ({ code: null, label: '', width });
const MOD = (code, label, width, modifier) => ({ code, label, width, modifier });

const MAIN_ROWS = [
  [
    KEY('Escape', 'Esc'),
    GAP(1),
    KEY('F1', 'F1'), KEY('F2', 'F2'), KEY('F3', 'F3'), KEY('F4', 'F4'),
    GAP(0.5),
    KEY('F5', 'F5'), KEY('F6', 'F6'), KEY('F7', 'F7'), KEY('F8', 'F8'),
    GAP(0.5),
    KEY('F9', 'F9'), KEY('F10', 'F10'), KEY('F11', 'F11'), KEY('F12', 'F12'),
  ],
  [
    KEY('Backquote', '`'),
    KEY('Digit1', '1'), KEY('Digit2', '2'), KEY('Digit3', '3'), KEY('Digit4', '4'), KEY('Digit5', '5'),
    KEY('Digit6', '6'), KEY('Digit7', '7'), KEY('Digit8', '8'), KEY('Digit9', '9'), KEY('Digit0', '0'),
    KEY('Minus', '-'), KEY('Equal', '='),
    KEY('Backspace', 'Bksp', 2),
  ],
  [
    KEY('Tab', 'Tab', 1.5),
    KEY('KeyQ', 'Q'), KEY('KeyW', 'W'), KEY('KeyE', 'E'), KEY('KeyR', 'R'), KEY('KeyT', 'T'),
    KEY('KeyY', 'Y'), KEY('KeyU', 'U'), KEY('KeyI', 'I'), KEY('KeyO', 'O'), KEY('KeyP', 'P'),
    KEY('BracketLeft', '['), KEY('BracketRight', ']'),
    KEY('Backslash', '\\', 1.5),
  ],
  [
    KEY('CapsLock', 'Caps', 1.75),
    KEY('KeyA', 'A'), KEY('KeyS', 'S'), KEY('KeyD', 'D'), KEY('KeyF', 'F'), KEY('KeyG', 'G'),
    KEY('KeyH', 'H'), KEY('KeyJ', 'J'), KEY('KeyK', 'K'), KEY('KeyL', 'L'),
    KEY('Semicolon', ';'), KEY('Quote', "'"),
    KEY('Enter', 'Enter', 2.25),
  ],
  [
    MOD('ShiftLeft', 'Shift', 2.25, 'shift'),
    KEY('KeyZ', 'Z'), KEY('KeyX', 'X'), KEY('KeyC', 'C'), KEY('KeyV', 'V'), KEY('KeyB', 'B'),
    KEY('KeyN', 'N'), KEY('KeyM', 'M'),
    KEY('Comma', ','), KEY('Period', '.'), KEY('Slash', '/'),
    MOD('ShiftRight', 'Shift', 2.75, 'shift'),
  ],
  [
    MOD('ControlLeft', 'Ctrl', 1.25, 'ctrl'),
    MOD('MetaLeft', 'Meta', 1.25, 'meta'),
    MOD('AltLeft', 'Alt', 1.25, 'alt'),
    KEY('Space', 'Space', 6.25),
    MOD('AltRight', 'Alt', 1.25, 'alt'),
    MOD('MetaRight', 'Meta', 1.25, 'meta'),
    KEY('ContextMenu', 'Menu', 1.25),
    MOD('ControlRight', 'Ctrl', 1.25, 'ctrl'),
  ],
];

const NAV_ROWS = [
  [GAP(1), KEY('ArrowUp', 'Up'), GAP(1)],
  [KEY('ArrowLeft', 'Left'), KEY('ArrowDown', 'Down'), KEY('ArrowRight', 'Right')],
];

export const KEYBOARD_BLOCKS = [
  { id: 'main', units: 15, rows: MAIN_ROWS },
  { id: 'nav', units: 3, rows: NAV_ROWS },
];

export const KEY_BY_CODE = new Map(
  KEYBOARD_BLOCKS.flatMap((block) => block.rows.flat())
    .filter((key) => key.code)
    .map((key) => [key.code, key]),
);
