// The page of https://links.smaltino.org/#/…, a link to a room, a message or a person
// where no app took it (on a device with Smaltino, Android and iOS open such a link in
// the app: android/app/src/official, the site's association files). What follows "#/" is
// as matrix.to's: `#pottery:example.org`, `!room:example.org/$event?via=example.org`,
// `@ada:example.org`, percent-encoded or not. It never reaches this server. The buttons
// lead to it in the web app (its own `#/…` address: web/src/outsideLink.ts), in the app
// on this device (a `matrix:` URI, as the Matrix spec has them), and in other apps
// (matrix.to). Run by node for the tests too (scripts/test-sign-in-links.sh), where there
// is no page.
"use strict";

(function () {
  /** The words of the page, by the language the browser prefers; English where there are none. */
  const WORDS = {
    en: {
      title: "Open in Smaltino",
      nothing: "This link does not say which room, message or person it leads to.",
      room: "A link to the room {name}.",
      event: "A link to a message in the room {name}.",
      user: "A link to {name}.",
      app: "Open in the app",
      web: "Open in the web app",
      get: "Get Smaltino",
      other: "Other apps",
      note: "Smaltino is an open source chat app for Matrix, for the web, Android and iOS. Another Matrix app opens this link too: choose Other apps.",
    },
    nl: {
      title: "Openen in Smaltino",
      nothing: "Deze link zegt niet naar welke kamer, welk bericht of welke persoon hij leidt.",
      room: "Een link naar de kamer {name}.",
      event: "Een link naar een bericht in de kamer {name}.",
      user: "Een link naar {name}.",
      app: "Openen in de app",
      web: "Openen in de web-app",
      get: "Smaltino downloaden",
      other: "Andere apps",
      note: "Smaltino is een opensource-chatapp voor Matrix, voor het web, Android en iOS. Een andere Matrix-app opent deze link ook: kies Andere apps.",
    },
    es: {
      title: "Abrir en Smaltino",
      nothing: "Este enlace no dice a qué sala, mensaje o persona lleva.",
      room: "Un enlace a la sala {name}.",
      event: "Un enlace a un mensaje de la sala {name}.",
      user: "Un enlace a {name}.",
      app: "Abrir en la app",
      web: "Abrir en la app web",
      get: "Descargar Smaltino",
      other: "Otras apps",
      note: "Smaltino es una app de chat de código abierto para Matrix, para la web, Android e iOS. Otra app de Matrix también abre este enlace: elige Otras apps.",
    },
  };

  /** The first of the languages asked for that the page has words in. */
  function language(asked) {
    for (const tag of asked) {
      const base = String(tag).toLowerCase().split("-")[0];
      if (base in WORDS) return base;
    }
    return "en";
  }

  /** `text` without its percent-encoding; nothing where that is broken. */
  function decoded(text) {
    try {
      return decodeURIComponent(text);
    } catch {
      return undefined;
    }
  }

  /** Whether `id` is a Matrix identifier with this sigil: something before and after a colon, or a room ID of room version 12 (no colon). */
  function identifier(id, sigils) {
    if (!id || !sigils.includes(id[0]) || /[\s/?#]/.test(id.slice(1))) return false;
    if (id[0] === "$") return id.length > 1;
    if (id[0] === "!") return /^![^:]+(:.+)?$/.test(id);
    return /^.[^:]+:.+$/.test(id);
  }

  /**
   * What the fragment (`#/…`) names: { kind: "room" | "event" | "user", id, event, via };
   * nothing where it names nothing.
   */
  function parse(fragment) {
    if (typeof fragment !== "string" || !fragment.startsWith("#/")) return undefined;
    const rest = fragment.slice(2);
    const at = rest.indexOf("?");
    const ids = (at < 0 ? rest : rest.slice(0, at)).replace(/^\/+|\/+$/g, "");
    const query = at < 0 ? "" : rest.slice(at + 1);
    // An alias written as it is (`#/#pottery:example.org`) has its own `#` in the fragment.
    const parts = ids.split("/").map(decoded);
    if (parts.length === 0 || parts.length > 2 || parts.some((part) => !part)) return undefined;
    const via = [];
    for (const item of query.split("&")) {
      const [key, value] = item.split("=");
      if (key === "via" && value) {
        const server = decoded(value.replace(/\+/g, " "));
        if (server && /^[A-Za-z0-9.\-:[\]]+$/.test(server)) via.push(server);
      }
    }
    const [first, second] = parts;
    if (parts.length === 1) {
      if (identifier(first, "@")) return { kind: "user", id: first, via };
      if (identifier(first, "#!")) return { kind: "room", id: first, via };
      return undefined;
    }
    // A room and a message in it, in either order, as matrix.to takes them.
    const [room, event] = first[0] === "$" ? [second, first] : [first, second];
    if (identifier(room, "#!") && identifier(event, "$")) return { kind: "event", id: room, event, via };
    return undefined;
  }

  /** A part of a link, percent-encoded, with the colon (and the sigils that may stand there) left as they are. */
  function encoded(part) {
    return encodeURIComponent(part).replace(/%3A/gi, ":").replace(/%40/g, "@").replace(/%24/g, "$");
  }

  /** The query of the servers to go through. */
  function viaQuery(via) {
    return via.length ? "?" + via.map((server) => "via=" + encodeURIComponent(server)).join("&") : "";
  }

  /** The fragment's rest, written anew (`%23pottery:example.org?via=…`), for matrix.to and the web app. */
  function rest(named) {
    const ids = named.kind === "event" ? [named.id, named.event] : [named.id];
    return ids.map(encoded).join("/") + viaQuery(named.via);
  }

  /** The same as a `matrix:` URI: `matrix:r/pottery:example.org`, `matrix:roomid/…/e/…`, `matrix:u/ada:example.org`. */
  function matrixUri(named) {
    const typed = (id) => ({ "#": "r/", "!": "roomid/", "@": "u/", $: "e/" })[id[0]] + encoded(id.slice(1));
    const ids = named.kind === "event" ? [named.id, named.event] : [named.id];
    return "matrix:" + ids.map(typed).join("/") + viaQuery(named.via);
  }

  /** The web app at it: its address (`base`, its start) with the fragment the web app reads. */
  function webLink(base, named) {
    return base.replace(/#.*$/, "") + "#/" + rest(named);
  }

  /** Other apps, through matrix.to. */
  function otherLink(named) {
    return "https://matrix.to/#/" + rest(named);
  }

  /** What the link is said to be, in `words`; the identifier filled in by `fill`. */
  function describe(named, words, fill) {
    if (!named) return [words.nothing];
    const said = words[named.kind];
    const at = said.indexOf("{name}");
    return [said.slice(0, at), fill(named.id), said.slice(at + "{name}".length)];
  }

  /** The page made to fit the link it was opened with. */
  function show() {
    const lang = language(navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language || "en"]);
    const words = WORDS[lang];
    document.documentElement.lang = lang;
    for (const element of document.querySelectorAll("[data-words]")) element.textContent = words[element.dataset.words];
    document.title = words.title;
    const named = parse(location.hash);
    const what = document.getElementById("what");
    what.replaceChildren(
      ...describe(named, words, (id) => {
        const strong = document.createElement("strong");
        strong.textContent = id;
        return strong;
      }),
    );
    if (!named) return;
    const web = document.getElementById("web");
    web.href = webLink(web.getAttribute("href"), named);
    document.getElementById("other").href = otherLink(named);
    // On a device the app is for, it may be there and not have taken the link (one typed or
    // pasted into the browser, or opened from this same site): its own kind of link opens it.
    if (/Android|iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1)) {
      const app = document.getElementById("app");
      app.href = matrixUri(named);
      app.hidden = false;
      web.className = "secondary";
    }
  }

  const api = { parse, matrixUri, webLink, otherLink, describe, language, WORDS };
  if (typeof module === "object" && module.exports) module.exports = api;
  if (typeof document === "object") show();
})();
