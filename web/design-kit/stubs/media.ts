// Stands in for src/media.ts in the design kit: no client, no network, so no pictures are
// fetched. A picture is drawn only where its address is a colour the kit made up
// (`pictureOf` below), as a plain disc of that colour; any other address stays without a
// picture, and the letter of the name stands in for it, as in the app until a picture comes.

const COLOUR = "kit-colour:";

/** The address that stands for a picture that is a plain disc of `colour` (a CSS colour). */
export function pictureOf(colour: string): string {
  return COLOUR + colour;
}

/** As the app's `useAvatar`: the picture to show, or nothing (the letter then stands in). */
export function useAvatar(_client: unknown, uri: string | null | undefined, _size?: number): string | undefined {
  if (!uri?.startsWith(COLOUR)) return undefined;
  const colour = uri.slice(COLOUR.length);
  // (Only what a colour is written with: it goes into the drawing as it is.)
  if (!/^[#a-zA-Z0-9(),.%\s-]+$/.test(colour)) return undefined;
  const drawing = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" height="1" fill="${colour}"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(drawing)}`;
}
