/**
 * `address` if it is a page on the web (http or https), else nothing. For what a server
 * gives the app to open (its sign-in page, its account page, where it asks to allow a
 * reset): such an address is opened only as a page, never as a `javascript:` address,
 * which would run in the app's own page, nor as any other scheme.
 */
export function webAddress(address: string): string | undefined {
  try {
    const url = new URL(address);
    return url.protocol === "https:" || url.protocol === "http:" ? url.href : undefined;
  } catch {
    return undefined;
  }
}
