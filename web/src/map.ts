// Maps of places: OpenStreetMap's own tiles, used as their
// tile usage policy asks (operations.osmfoundation.org/policies/tiles):
//
// - only the tiles of what is on screen are fetched, never ahead and never for later;
// - the browser keeps them as their caching headers say (nothing here asks for them anew);
// - the browser names itself, and each tile is asked for with this site as its Referer
//   (the site sends no Referer elsewhere: each tile's request says otherwise, `Tile`);
// - "© OpenStreetMap contributors" stands on every map, leading to their copyright page;
// - where the tiles come from is said in `map.json` beside the page, so that it can be
//   changed on the site without a new version of the app (Android reads the same file).
//
// OpenStreetMap learns which part of the map is looked at. For a place sent in an
// encrypted room that is something only its people should know, so there a map is drawn
// only where the user has said so (`sealedMaps`).

/** Pixels on a side of a tile. */
export const TILE = 256;

/** How far in a map may be zoomed: OpenStreetMap's tiles go to 19. */
export const MAX_ZOOM = 19;
export const MIN_ZOOM = 1;

/** The zoom a place is shown at: streets and their names. */
export const PLACE_ZOOM = 16;

/** Where tiles come from, and whose they are. */
export type MapSource = {
  /** Its `{z}`, `{x}` and `{y}` become the tile's zoom, column and row. */
  tiles: string;
  attribution: string;
  /** Where the attribution leads. */
  copyright: string;
  /** Where a mistake in the map is reported. */
  fix: string;
};

const OPENSTREETMAP: MapSource = {
  tiles: "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
  attribution: "© OpenStreetMap contributors",
  copyright: "https://www.openstreetmap.org/copyright",
  fix: "https://www.openstreetmap.org/fixthemap",
};

let source: Promise<MapSource> | undefined;

/** Tiles for the tests, from the test's own server: tests never ask OpenStreetMap. */
const TEST_TILES = import.meta.env.VITE_SMALTINO_MAP_TILES as string | undefined;

/** Where tiles come from: as `map.json` beside the page says, else OpenStreetMap. */
export function mapSource(): Promise<MapSource> {
  if (TEST_TILES) return Promise.resolve({ ...OPENSTREETMAP, tiles: TEST_TILES });
  source ??= fetch(`${import.meta.env.BASE_URL}map.json`)
    .then((answer) => (answer.ok ? (answer.json() as Promise<Partial<MapSource>>) : ({} as Partial<MapSource>)))
    .then((said) => {
      const tiles = typeof said.tiles === "string" && /^https?:\/\/.*\{z\}.*\{x\}.*\{y\}/.test(said.tiles) ? said.tiles : OPENSTREETMAP.tiles;
      const text = (value: unknown, otherwise: string) => (typeof value === "string" && value.trim() ? value : otherwise);
      return {
        tiles,
        attribution: text(said.attribution, OPENSTREETMAP.attribution),
        copyright: text(said.copyright, OPENSTREETMAP.copyright),
        fix: text(said.fix, OPENSTREETMAP.fix),
      };
    })
    .catch(() => OPENSTREETMAP);
  return source;
}

/** The address of one tile. */
export function tileUrl(source: MapSource, zoom: number, x: number, y: number): string {
  return source.tiles.replace("{z}", String(zoom)).replace("{x}", String(x)).replace("{y}", String(y));
}

/** The farthest north and south the map goes: Web Mercator ends there. */
const EDGE = 85.051_128_78;

/** Where a place lies on the whole map at `zoom` (Web Mercator), in pixels from its top left. */
export function project(latitude: number, longitude: number, zoom: number): { x: number; y: number } {
  const size = TILE * 2 ** zoom;
  const φ = (Math.max(-EDGE, Math.min(EDGE, latitude)) * Math.PI) / 180;
  return {
    x: ((longitude + 180) / 360) * size,
    y: ((1 - Math.log(Math.tan(φ) + 1 / Math.cos(φ)) / Math.PI) / 2) * size,
  };
}

/** The place at a point of the whole map at `zoom`; west and east go round. */
export function unproject(x: number, y: number, zoom: number): { latitude: number; longitude: number } {
  const size = TILE * 2 ** zoom;
  const longitude = ((((x / size) * 360) % 360) + 540) % 360 - 180;
  const n = Math.PI - (2 * Math.PI * Math.max(0, Math.min(size, y))) / size;
  return { latitude: (180 / Math.PI) * Math.atan(Math.sinh(n)), longitude };
}

/** A place as openstreetmap.org shows it, to open it there. */
export function placeLink(latitude: number, longitude: number): string {
  const lat = latitude.toFixed(6);
  const lon = longitude.toFixed(6);
  return `https://www.openstreetmap.org/?mlat=${lat}&mlon=${lon}#map=${PLACE_ZOOM}/${lat}/${lon}`;
}

/** A place in degrees, as people write it: "52.37022° N, 4.89517° E". */
export function degrees(latitude: number, longitude: number): string {
  const lat = `${Math.abs(latitude).toFixed(5)}° ${latitude < 0 ? "S" : "N"}`;
  const lon = `${Math.abs(longitude).toFixed(5)}° ${longitude < 0 ? "W" : "E"}`;
  return `${lat}, ${lon}`;
}

const SEALED = "smaltino.maps-sealed";
export const SEALED_CHANGED = "smaltino-maps-changed";

/** Whether places sent in encrypted rooms are drawn on a map, which shows them to OpenStreetMap. */
export function sealedMaps(): boolean {
  try {
    return localStorage.getItem(SEALED) === "on";
  } catch {
    return false;
  }
}

export function setSealedMaps(on: boolean) {
  try {
    if (on) localStorage.setItem(SEALED, "on");
    else localStorage.removeItem(SEALED);
  } catch {
    // Without storage it stays as it was.
  }
  window.dispatchEvent(new Event(SEALED_CHANGED));
}
