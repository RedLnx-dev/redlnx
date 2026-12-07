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

import { worldMapUrl } from './photo-map-runtime.js';

const VECTOR_TILES = 'https://tiles.openfreemap.org/planet';
const GLYPHS = 'https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf';
const OFFLINE_ATTRIBUTION = '<a href="https://www.naturalearthdata.com/" target="_blank" rel="noopener noreferrer">Natural Earth</a>';
const ONLINE_ATTRIBUTION = '<a href="https://openfreemap.org" target="_blank" rel="noopener noreferrer">OpenFreeMap</a> <a href="https://www.openmaptiles.org/" target="_blank" rel="noopener noreferrer">© OpenMapTiles</a> <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener noreferrer">© OpenStreetMap contributors</a>';

const polygons = ['match', ['geometry-type'], ['Polygon', 'MultiPolygon'], true, false];
const lines = ['match', ['geometry-type'], ['LineString', 'MultiLineString'], true, false];
const zoomed = (...stops) => ['interpolate', ['linear'], ['zoom'], ...stops];

function road(id, classes, color, minzoom, widths) {
  return {
    id, type: 'line', source: 'openmaptiles', 'source-layer': 'transportation', minzoom,
    filter: ['all', lines, ['match', ['get', 'class'], classes, true, false]],
    layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': color, 'line-width': zoomed(...widths) },
  };
}

function label(id, layer, theme, { filter, minzoom = 0, maxzoom = 24, font = 'Noto Sans Regular', size, color = theme.label, upper = false, line = false }) {
  return {
    id, type: 'symbol', source: 'openmaptiles', 'source-layer': layer, minzoom, maxzoom, filter,
    layout: {
      'text-field': theme.name,
      'text-font': [font],
      'text-size': size,
      'text-transform': upper ? 'uppercase' : 'none',
      'text-letter-spacing': upper ? 0.12 : 0,
      'text-max-width': 8,
      ...(line ? { 'symbol-placement': 'line', 'text-rotation-alignment': 'map' } : {}),
    },
    paint: { 'text-color': color, 'text-halo-color': theme.land, 'text-halo-width': 1.2 },
  };
}

function vectorLayers(theme) {
  const place = (classes) => ['match', ['get', 'class'], classes, true, false];
  return [
    { id: 'land', type: 'background', paint: { 'background-color': theme.land } },
    { id: 'water', type: 'fill', source: 'openmaptiles', 'source-layer': 'water', filter: ['all', polygons, ['!=', ['get', 'brunnel'], 'tunnel']], paint: { 'fill-color': theme.water, 'fill-antialias': false } },
    { id: 'waterway', type: 'line', source: 'openmaptiles', 'source-layer': 'waterway', minzoom: 8, filter: lines, paint: { 'line-color': theme.water, 'line-width': zoomed(8, 0.5, 14, 2) } },
    { id: 'building', type: 'fill', source: 'openmaptiles', 'source-layer': 'building', minzoom: 14, paint: { 'fill-color': theme.building } },
    { id: 'boundary-state', type: 'line', source: 'openmaptiles', 'source-layer': 'boundary', minzoom: 4, filter: ['all', ['==', ['get', 'admin_level'], 4], ['!=', ['get', 'maritime'], 1]], paint: { 'line-color': theme.boundary, 'line-width': 0.6, 'line-dasharray': [2, 2] } },
    { id: 'boundary-country', type: 'line', source: 'openmaptiles', 'source-layer': 'boundary', filter: ['all', ['==', ['get', 'admin_level'], 2], ['!=', ['get', 'maritime'], 1]], paint: { 'line-color': theme.boundary, 'line-width': zoomed(0, 0.6, 8, 1.4) } },
    road('road-minor', ['minor', 'service', 'track'], theme.roadMinor, 12, [12, 0.5, 16, 4]),
    road('road-major', ['primary', 'secondary', 'tertiary', 'trunk'], theme.roadMajor, 6, [6, 0.4, 16, 6]),
    road('road-motorway', ['motorway'], theme.roadMajor, 5, [5, 0.6, 16, 8]),
    label('water-name', 'water_name', theme, { filter: ['match', ['geometry-type'], ['Point', 'MultiPoint'], true, false], font: 'Noto Sans Italic', size: zoomed(0, 10, 6, 13), upper: true }),
    label('water-name-line', 'water_name', theme, { filter: lines, font: 'Noto Sans Italic', size: 11, line: true }),
    label('road-name', 'transportation_name', theme, { filter: lines, minzoom: 13, size: 10, line: true }),
    label('place-village', 'place', theme, { filter: place(['village', 'hamlet', 'suburb']), minzoom: 11, size: 10 }),
    label('place-town', 'place', theme, { filter: place(['town']), minzoom: 8, size: zoomed(8, 10, 14, 13) }),
    label('place-city', 'place', theme, { filter: place(['city']), minzoom: 4, size: zoomed(4, 10, 12, 16), color: theme.labelStrong }),
    label('place-state', 'place', theme, { filter: place(['state']), minzoom: 5, maxzoom: 8, size: 10, upper: true }),
    label('place-country', 'place', theme, { filter: place(['country']), maxzoom: 7, font: 'Noto Sans Bold', size: zoomed(1, 9, 6, 13), color: theme.labelStrong, upper: true }),
  ];
}

// Online maps draw OpenMapTiles vectors in the theme's own colors; offline
// maps keep the bundled Natural Earth land. Both use the same land and water.
export function photoMapStyle(theme, online, globe) {
  const projection = { type: globe ? 'globe' : 'mercator' };
  if (online) {
    return {
      version: 8, projection, glyphs: GLYPHS,
      sources: { openmaptiles: { type: 'vector', url: VECTOR_TILES, attribution: ONLINE_ATTRIBUTION } },
      layers: vectorLayers(theme),
    };
  }
  return {
    version: 8, projection,
    sources: { land: { type: 'geojson', data: worldMapUrl(), attribution: OFFLINE_ATTRIBUTION } },
    layers: [
      { id: 'ocean', type: 'background', paint: { 'background-color': theme.water } },
      { id: 'land', type: 'fill', source: 'land', paint: { 'fill-color': theme.land } },
      { id: 'coast', type: 'line', source: 'land', paint: { 'line-color': theme.boundary, 'line-width': 1 } },
    ],
  };
}
