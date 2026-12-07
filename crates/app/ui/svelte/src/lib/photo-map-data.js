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

export function pointFeatures(points) {
  return {
    type: 'FeatureCollection',
    features: points.map((point) => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [point.longitude, point.latitude] },
      properties: { photoId: point.photoId || '', coverId: point.coverId || '', count: point.count || 1, bounds: point.bounds || null },
    })),
  };
}

export function trackFeatures(segments) {
  return {
    type: 'FeatureCollection',
    features: segments.filter((segment) => segment.coordinates.length > 1).map((segment) => {
      let previous = segment.coordinates[0][0];
      const coordinates = segment.coordinates.map(([longitude, latitude]) => {
        const unwrapped = longitude + 360 * Math.round((previous - longitude) / 360);
        previous = unwrapped;
        return [unwrapped, latitude];
      });
      return { type: 'Feature', properties: {}, geometry: { type: 'LineString', coordinates } };
    }),
  };
}

export function displayBounds(bounds) {
  if (!bounds) return undefined;
  const [west, south, east, north] = bounds;
  return [[west, south], [east < west ? east + 360 : east, north]];
}

export function geometryBounds(points, segments) {
  const coordinates = [...points.map((point) => [point.longitude, point.latitude]), ...segments.flatMap((segment) => segment.coordinates)];
  if (!coordinates.length) return null;
  const longitudes = coordinates.map(([longitude]) => ((longitude + 180) % 360 + 360) % 360 - 180).sort((a, b) => a - b);
  let gap = -1;
  let start = 0;
  for (let index = 0; index < longitudes.length; index += 1) {
    const next = index + 1 === longitudes.length ? longitudes[0] + 360 : longitudes[index + 1];
    if (next - longitudes[index] > gap) { gap = next - longitudes[index]; start = (index + 1) % longitudes.length; }
  }
  let south = 90;
  let north = -90;
  for (const [, latitude] of coordinates) { south = Math.min(south, latitude); north = Math.max(north, latitude); }
  return [longitudes[start], south, longitudes[(start + longitudes.length - 1) % longitudes.length], north];
}
