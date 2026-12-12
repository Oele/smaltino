// The page links.smaltino.org shows for a link to a room, a message or a person where no
// app took it (deploy/sign-in-links/links.js): what it reads in the fragment, and where its
// buttons lead. `node --test scripts/test-links-page.cjs`; scripts/test-sign-in-links.sh runs it.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const root = path.join(__dirname, "..");
const page = require(path.join(root, "deploy/sign-in-links/links.js"));

test("rooms, messages and people as matrix.to writes them, encoded or not", () => {
  assert.deepEqual(page.parse("#/#pottery:example.org"), { kind: "room", id: "#pottery:example.org", via: [] });
  assert.deepEqual(page.parse("#/%23pottery:example.org"), { kind: "room", id: "#pottery:example.org", via: [] });
  assert.deepEqual(page.parse("#/!kiln:example.org?via=example.org&via=other.example%3A8448"), {
    kind: "room",
    id: "!kiln:example.org",
    via: ["example.org", "other.example:8448"],
  });
  // A room ID of room version 12 has no server in it.
  assert.equal(page.parse("#/!c2tpbG4ga2lsbg?via=example.org").kind, "room");
  assert.deepEqual(page.parse("#/!kiln:example.org/$fired"), { kind: "event", id: "!kiln:example.org", event: "$fired", via: [] });
  assert.deepEqual(page.parse("#/%24fired/%21kiln%3Aexample.org"), { kind: "event", id: "!kiln:example.org", event: "$fired", via: [] });
  assert.deepEqual(page.parse("#/#pottery:example.org/$fired/"), { kind: "event", id: "#pottery:example.org", event: "$fired", via: [] });
  assert.deepEqual(page.parse("#/@ada:example.org"), { kind: "user", id: "@ada:example.org", via: [] });
  assert.deepEqual(page.parse("#/%40ada%3Aexample.org?action=chat"), { kind: "user", id: "@ada:example.org", via: [] });
});

test("anything else names nothing", () => {
  for (const fragment of [
    "",
    "#",
    "#/",
    "#/ada",
    "#pottery:example.org",
    "#/#pottery",
    "#/@ada",
    "#/$fired",
    "#/@ada:example.org/$fired",
    "#/!kiln:example.org/!other:example.org",
    "#/!kiln:example.org/$fired/$again",
    "#/%E0%A4%A",
    "#/#pottery :example.org",
    undefined,
  ]) {
    assert.equal(page.parse(fragment), undefined, String(fragment));
  }
  // Servers to go through that are not server names are left out.
  assert.deepEqual(page.parse("#/#pottery:example.org?via=javascript:alert(1)&via=example.org").via, ["example.org"]);
});

test("matrix: URIs as the Matrix spec has them", () => {
  const uri = (fragment) => page.matrixUri(page.parse(fragment));
  assert.equal(uri("#/#pottery:example.org"), "matrix:r/pottery:example.org");
  assert.equal(uri("#/!kiln:example.org?via=example.org"), "matrix:roomid/kiln:example.org?via=example.org");
  assert.equal(uri("#/!kiln:example.org/$fired?via=example.org&via=b.example"), "matrix:roomid/kiln:example.org/e/fired?via=example.org&via=b.example");
  assert.equal(uri("#/#pottery:example.org/$fired"), "matrix:r/pottery:example.org/e/fired");
  assert.equal(uri("#/@ada:example.org"), "matrix:u/ada:example.org");
  // What is not plain ASCII is encoded; what could end the identifier early is no identifier.
  assert.equal(uri("#/%23caf%C3%A9+glaze:example.org"), "matrix:r/caf%C3%A9%2Bglaze:example.org");
  assert.equal(page.parse("#/%23pot%2Ftery:example.org"), undefined);
});

test("the web app and the other apps get the same fragment, written anew", () => {
  const named = page.parse("#/#pottery:example.org?via=example.org");
  assert.equal(page.webLink("https://chat.example.org/", named), "https://chat.example.org/#/%23pottery:example.org?via=example.org");
  assert.equal(page.webLink("https://chat.example.org/#old", named), "https://chat.example.org/#/%23pottery:example.org?via=example.org");
  assert.equal(page.otherLink(named), "https://matrix.to/#/%23pottery:example.org?via=example.org");
  const message = page.parse("#/$fired/!kiln:example.org");
  assert.equal(page.otherLink(message), "https://matrix.to/#/!kiln:example.org/$fired");
  // Read again, each says what was read.
  for (const fragment of ["#/#pottery:example.org?via=example.org", "#/!kiln:example.org/$fired", "#/@ada:example.org"]) {
    const once = page.parse(fragment);
    assert.deepEqual(page.parse(page.otherLink(once).replace("https://matrix.to/", "")), once);
  }
});

test("said in the browser's language, English where the page has none", () => {
  assert.equal(page.language(["nl-NL", "en"]), "nl");
  assert.equal(page.language(["fr-FR", "es-ES"]), "es");
  assert.equal(page.language(["fr"]), "en");
  for (const words of Object.values(page.WORDS)) {
    assert.deepEqual(Object.keys(words).sort(), Object.keys(page.WORDS.en).sort());
    for (const kind of ["room", "event", "user"]) assert.ok(words[kind].includes("{name}"));
  }
  const named = page.parse("#/@ada:example.org");
  assert.deepEqual(page.describe(named, page.WORDS.en, (id) => `<${id}>`), ["A link to ", "<@ada:example.org>", "."]);
  assert.deepEqual(page.describe(undefined, page.WORDS.es, String), [page.WORDS.es.nothing]);
});

test("the page names the web app the repository publishes, and its own words in each language", () => {
  const html = fs.readFileSync(path.join(root, "deploy/sign-in-links/index.html"), "utf8");
  const site = fs.readFileSync(path.join(root, "deploy/chat.cluephone.org.conf"), "utf8");
  const host = site.match(/^\s*server_name\s+([^;\s]+);/m)[1];
  assert.match(html, new RegExp(`id="web" href="https://${host.replace(/\./g, "\\.")}/"`));
  for (const [, key, text] of html.matchAll(/data-words="(\w+)">([^<]*)</g)) {
    assert.equal(text, page.WORDS.en[key], key);
  }
  assert.match(html, /<title>Open in Smaltino<\/title>/);
});
