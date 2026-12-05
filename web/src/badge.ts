// A count on the tab's icon, next to the one in the title: drawn over the app's icon.
//
// Drawn and written only when what it shows changes ("3", "99+", or nothing), and then once on
// each of the page's icons: every address written there has the browser load the icon anew.

const ICON = "/apple-touch-icon.png";

let plain: { link: HTMLLinkElement; href: string; type: string | null }[] | undefined;
let icon: Promise<HTMLImageElement> | undefined;
/** What it is drawn on, kept from one count to the next. */
let canvas: HTMLCanvasElement | undefined;
/** What the icons show, or are about to: the count as it is written on them, "" for none; undefined where that is not known. */
let shown: string | undefined = "";
let generation = 0;

function loadIcon(): Promise<HTMLImageElement> {
  return (icon ??= new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("the icon could not be loaded"));
    image.src = ICON;
  }));
}

/** Writes an address (and its type) on a link, where it is not what the link has already. */
function write(link: HTMLLinkElement, href: string, type: string | null): void {
  if (link.getAttribute("href") !== href) link.href = href;
  if (!type) link.removeAttribute("type");
  else if (link.getAttribute("type") !== type) link.type = type;
}

/** Shows `count` on the tab's icon, or the plain icon for 0. */
export async function showBadge(count: number): Promise<void> {
  const text = count <= 0 ? "" : count > 99 ? "99+" : String(count);
  // What it shows already: nothing to draw, nothing to write.
  if (text === shown) return;
  shown = text;
  const mine = ++generation;
  const links = [...document.querySelectorAll<HTMLLinkElement>('link[rel~="icon"]')];
  if (links.length === 0) return;
  plain ??= links.map((link) => ({ link, href: link.getAttribute("href") ?? "", type: link.getAttribute("type") }));
  if (!text) {
    for (const { link, href, type } of plain) write(link, href, type);
    return;
  }
  const failed = () => {
    // Not drawn: asked for again, it is tried again.
    if (mine === generation) shown = undefined;
  };
  let image: HTMLImageElement;
  try {
    image = await loadIcon();
  } catch {
    return failed();
  }
  // A later count has taken over meanwhile.
  if (mine !== generation) return;
  const size = 64;
  canvas ??= Object.assign(document.createElement("canvas"), { width: size, height: size });
  const ctx = canvas.getContext("2d");
  if (!ctx) return failed();
  ctx.clearRect(0, 0, size, size);
  ctx.drawImage(image, 0, 0, size, size);
  // A red disc in the bottom right corner with the count in it, as Element has it: large
  // enough to be read where a tab's icon is a few millimetres wide (well over half the
  // icon's height), and wider for more than one figure.
  ctx.font = `bold ${text.length > 2 ? 24 : text.length > 1 ? 30 : 34}px system-ui, sans-serif`;
  const height = 40;
  const width = Math.min(size, Math.max(height, ctx.measureText(text).width + 10));
  const centre = { x: size - width / 2, y: size - height / 2 };
  ctx.fillStyle = "#d1322b";
  ctx.beginPath();
  ctx.roundRect(centre.x - width / 2, centre.y - height / 2, width, height, height / 2);
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(text, centre.x, centre.y + 2);
  const url = canvas.toDataURL("image/png");
  for (const { link } of plain) write(link, url, "image/png");
}
