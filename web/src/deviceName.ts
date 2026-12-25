/**
 * What this browser is called among the devices of an account: "Smaltino web (Firefox,
 * Windows)". The browser and the system as they name themselves; what does not name itself so
 * is left out. Everyone in a conversation with the account may be told a device's name, so
 * there is no more in it than tells one's own devices apart: no versions.
 *
 * (Not in the app's language: the name is the account's, and is read on its other devices.)
 */
export function deviceName({ userAgent, maxTouchPoints } = navigator as Pick<Navigator, "userAgent" | "maxTouchPoints">): string {
  const named = (names: [RegExp, string][]) => names.find(([sign]) => sign.test(userAgent))?.[1];
  // (Most name others besides themselves, for sites that look for those: the first that fits.)
  const browser = named([
    [/\bEdg(e|A|iOS)?\//, "Edge"],
    [/\b(OPR|OPX|Opera)\//, "Opera"],
    [/\bSamsungBrowser\//, "Samsung Internet"],
    [/\b(Firefox|FxiOS)\//, "Firefox"],
    [/\b(Headless)?(Chrome|Chromium|CriOS)\//, "Chrome"],
    [/\bVersion\/.*\bSafari\//, "Safari"],
  ]);
  const system = named([
    [/\bWindows\b/, "Windows"],
    [/\biPhone\b/, "iPhone"],
    [/\biPad\b/, "iPad"],
    // An iPad says it is a Mac, which has no screen to touch.
    [/\bMacintosh\b/, maxTouchPoints > 1 ? "iPad" : "Mac"],
    [/\bAndroid\b/, "Android"],
    [/\bCrOS\b/, "ChromeOS"],
    [/\bLinux\b/, "Linux"],
  ]);
  const where = [browser, system].filter(Boolean).join(", ");
  return where ? `Smaltino web (${where})` : "Smaltino web";
}
