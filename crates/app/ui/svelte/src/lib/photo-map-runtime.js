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

let libraryPromise;
let cssPromise;
let stylesheet;
let users = 0;

export async function acquireMapLibre() {
  users += 1;
  if (!stylesheet) {
    stylesheet = document.createElement('link');
    stylesheet.rel = 'stylesheet';
    stylesheet.href = new URL('./maplibre-gl.css', import.meta.url).href;
    cssPromise = new Promise((resolve, reject) => {
      stylesheet.onload = resolve;
      stylesheet.onerror = () => reject(new Error('MapLibre stylesheet could not be loaded'));
    });
    document.head.append(stylesheet);
  }
  let released = false;
  const release = () => {
    if (released) return;
    released = true;
    users -= 1;
    if (!users) {
      stylesheet?.remove();
      stylesheet = null;
      cssPromise = null;
    }
  };
  try {
    libraryPromise ||= import('maplibre-gl').catch((error) => {
      libraryPromise = null;
      throw error;
    });
    const [library] = await Promise.all([libraryPromise, cssPromise]);
    if (!library?.Map) throw new Error('MapLibre module could not be loaded');
    library.setWorkerUrl(new URL('./maplibre-gl-worker.mjs', import.meta.url).href);
    return { library, release };
  } catch (error) {
    release();
    throw error;
  }
}

export const worldMapUrl = () => new URL('../../assets/maps/natural-earth-land.geojson', import.meta.url).href;
