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

// The src and pixel size of whatever the develop preview is currently showing,
// for the surfaces that mirror it (the navigator).
//
// Neither size source holds alone:
//
//   - the preview element knows the crop, but keeps the previous frame until
//     the new one paints, and in native-preview mode holds a transparent SVG
//     placeholder sized from the unrotated sensor (landscape for portraits);
//   - the metadata knows the orientation at open, but not a later crop.
//
// The element wins while it shows a real raster, the metadata covers the gap,
// and the placeholder is ignored.
const PLACEHOLDER = 'data:image/svg+xml';

export function createPreviewImageSource(getImage, getFallback = () => null) {
  let src = $state('');
  let width = $state(3);
  let height = $state(2);

  function adopt(w, h) {
    if (!(w > 1) || !(h > 1)) return true;
    width = w;
    height = h;
    return false;
  }

  function rasterSize(image) {
    const current = image.currentSrc || image.src || '';
    if (!current || current.startsWith(PLACEHOLDER)) return null;
    return image.naturalWidth > 1 && image.naturalHeight > 1
      ? { width: image.naturalWidth, height: image.naturalHeight }
      : null;
  }

  $effect(() => {
    const image = getImage();
    const fallback = getFallback();
    if (!image) {
      src = '';
      return;
    }

    const sync = () => {
      const current = image.currentSrc || image.src || '';
      src = current && !current.startsWith(PLACEHOLDER) ? current : fallback?.src || '';
      const raster = rasterSize(image);
      if (raster) adopt(raster.width, raster.height);
      else adopt(Number(fallback?.width), Number(fallback?.height));
    };

    sync();

    const observer = new MutationObserver(sync);
    observer.observe(image, { attributes: true, attributeFilter: ['src'] });
    image.addEventListener('load', sync);
    return () => {
      observer.disconnect();
      image.removeEventListener('load', sync);
    };
  });

  return {
    get src() {
      return src;
    },
    get width() {
      return width;
    },
    get height() {
      return height;
    },
  };
}
