// Makes the colours of the clients, as Material 3's colour roles, for every theme that can be
// chosen by the user. Regenerate with scripts/make-theme.sh.
//
// - The default uses Material’s tonal spot scheme on neutral grey surfaces.
//   The gold accent can be changed independently. Conversations use black on
//   white in light mode and white on black in dark mode.
// - ten known colour schemes, each from its maker's published palette: Solarized Light and
//   Dark, Gruvbox Light and Dark, Catppuccin Latte and Mocha (each pair one theme, light or
//   dark as the device is set or as chosen), and Nord, Dracula, One Dark and Tokyo Night (dark
//   only). Grounds from the scheme's base, its containers by stepping its base shades, words
//   from its foreground shades, the accent its own signature colour, errors its red, edges its
//   grey. The conversation follows the scheme too: Solarized does not feel like Solarized with
//   a white conversation in it.
//
// Every theme holds to the pairs in pairs.json (words 4.5:1, a lone edge 3:1, a marked message's
// ground 1.2:1 from the conversation's): where a scheme's own colour falls short, its tone is
// moved within its own hue until it holds, and the change is said; one that cannot be made to
// hold stops the run. Where words fall short on the ground of a message that is marked (one a
// search led to, one that names the user), that ground moves and not the words, which keep the
// scheme's own colour. scripts/check-theme.py checks what was made again.
//
// Writes web/src/theme.css (custom properties, --md-sys-color-* and the conversation's
// --in-chat-*, a block for each theme, chosen by data-palette and data-accent on <html>),
// web/src/themes.ts (what the settings offer), the Android app's ui/Colors.kt (a ColorScheme
// for each theme, light and dark) and the iOS app's Theme.swift (each role as a colour that is
// light by day and dark by night, of the theme chosen, the accent on iOS's glass, made to
// hold on it: pairs.json's `glass`, and the accent under iOS's own white words: pairs.json's
// `white`), the web's words while hovered and pressed (--hover-* and --pressed-* in theme.css:
// pairs.json's `states`), and scripts/theme/themes.json (every
// role of every theme, for the check). The files are made, not written: change a palette here
// and run it again.
import { readFileSync, writeFileSync } from "node:fs";
import {
  DynamicScheme, Hct, MaterialDynamicColors, SchemeTonalSpot, TonalPalette, argbFromHex, hexFromArgb,
} from "@material/material-color-utilities";

// Material's colour roles, by the names Compose gives them.
const ROLES = [
  "primary", "onPrimary", "primaryContainer", "onPrimaryContainer", "inversePrimary",
  "secondary", "onSecondary", "secondaryContainer", "onSecondaryContainer",
  "tertiary", "onTertiary", "tertiaryContainer", "onTertiaryContainer",
  "background", "onBackground", "surface", "onSurface", "surfaceVariant", "onSurfaceVariant", "surfaceTint",
  "inverseSurface", "inverseOnSurface",
  "error", "onError", "errorContainer", "onErrorContainer",
  "outline", "outlineVariant", "scrim",
  "surfaceBright", "surfaceDim",
  "surfaceContainer", "surfaceContainerHigh", "surfaceContainerHighest", "surfaceContainerLow", "surfaceContainerLowest",
];
// The conversation's own roles (Android's InChatColours, iOS's InChat, the web's block for
// .messages): Material's neutral roles by their names, and the grounds of one's own messages
// and of one that names the user.
const IN_CHAT = [
  "surface", "onSurface", "surfaceVariant", "onSurfaceVariant", "outline", "outlineVariant",
  "surfaceContainerLowest", "surfaceContainerLow", "surfaceContainer", "surfaceContainerHigh", "surfaceContainerHighest",
  "surfaceBright", "surfaceDim", "own", "mention",
];

// ── Colour sums ──────────────────────────────────────────────────────────────────────────

const channels = (hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
const hexOf = (rgb) => `#${rgb.map((c) => Math.round(Math.min(255, Math.max(0, c))).toString(16).padStart(2, "0")).join("")}`.toUpperCase();
const upper = (hex) => hex.toUpperCase();
/** `share` of `a` and the rest of `b`, in sRGB as CSS's color-mix(in srgb) has it. */
const mix = (a, b, share) => hexOf(channels(a).map((c, i) => c * share + channels(b)[i] * (1 - share)));
function luminance(hex) {
  const [r, g, b] = channels(hex).map((c) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
/** WCAG's contrast ratio of two colours. */
function contrast(a, b) {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}
/** The colour with its tone (HCT's lightness) moved by `by`, its hue kept. */
function toned(hex, by) {
  const hct = Hct.fromInt(argbFromHex(hex));
  return upper(hexFromArgb(Hct.from(hct.hue, hct.chroma, Math.min(100, Math.max(0, hct.tone + by))).toInt()));
}
/** The colour at a lower chroma (HCT's colourfulness), its hue and tone kept. */
function calmer(hex, share) {
  const hct = Hct.fromInt(argbFromHex(hex));
  return upper(hexFromArgb(Hct.from(hct.hue, hct.chroma * share, hct.tone).toInt()));
}

// ── smaltino's own ───────────────────────────────────────────────────────────────────────

// Its accents: seeds of Material's tonal spot, each on the same grey grounds. The icon's gold
// first, as it comes.
const ACCENTS = [
  { id: "gold", name: "Gold", seed: "#C98A12" },
  { id: "orange", name: "Orange", seed: "#E0701A" },
  { id: "rose", name: "Rose", seed: "#D04F7A" },
  { id: "purple", name: "Purple", seed: "#8A4FD0" },
  { id: "blue", name: "Blue", seed: "#3B6FD8" },
  { id: "teal", name: "Teal", seed: "#128C8C" },
  { id: "green", name: "Green", seed: "#3A8D3E" },
];

function tonalSpot(seedHex, dark) {
  const seed = Hct.fromInt(argbFromHex(seedHex));
  const spot = new SchemeTonalSpot(seed, dark, 0);
  // Tonal spot as it is, with its two neutral palettes at no colour (chroma 0: greys).
  const grey = TonalPalette.fromHueAndChroma(seed.hue, 0);
  const made = new DynamicScheme({
    sourceColorHct: seed, variant: spot.variant, contrastLevel: spot.contrastLevel, isDark: dark,
    platform: spot.platform, specVersion: spot.specVersion,
    primaryPalette: spot.primaryPalette, secondaryPalette: spot.secondaryPalette,
    tertiaryPalette: spot.tertiaryPalette, errorPalette: spot.errorPalette,
    neutralPalette: grey, neutralVariantPalette: grey,
  });
  const roles = Object.fromEntries(ROLES.map((role) => [role, upper(hexFromArgb(MaterialDynamicColors[role].getArgb(made)))]));
  // The conversation: black on white, white on black regardless of the
  // accent; one's own messages a step darker (lighter by night) than everyone else's; one
  // that names the user on the accent's container, by night 60% of it over the black, where
  // at full strength it glared.
  const inChat = dark
    ? {
        surface: "#000000", onSurface: "#FFFFFF", surfaceVariant: "#2A2A2A", onSurfaceVariant: "#B3B3B3",
        outline: "#8A8A8A", outlineVariant: "#3A3A3A", surfaceContainerLowest: "#000000", surfaceContainerLow: "#121212",
        surfaceContainer: "#1A1A1A", surfaceContainerHigh: "#242424", surfaceContainerHighest: "#2E2E2E",
        surfaceBright: "#2E2E2E", surfaceDim: "#000000", own: "#313131", mention: mix(roles.primaryContainer, "#000000", 0.6),
      }
    : {
        surface: "#FFFFFF", onSurface: "#000000", surfaceVariant: "#E8E8E8", onSurfaceVariant: "#5E5E5E",
        outline: "#8A8A8A", outlineVariant: "#D4D4D4", surfaceContainerLowest: "#FFFFFF", surfaceContainerLow: "#F7F7F7",
        surfaceContainer: "#F2F2F2", surfaceContainerHigh: "#ECECEC", surfaceContainerHighest: "#E6E6E6",
        surfaceBright: "#FFFFFF", surfaceDim: "#DEDEDE", own: "#DFDFDF", mention: roles.primaryContainer,
      };
  return { roles, inChat };
}

// ── The known colour schemes ─────────────────────────────────────────────────────────────

// Each as its maker publishes it.
// Solarized, Ethan Schoonover: https://ethanschoonover.com/solarized/
const SOLARIZED = {
  base03: "#002B36", base02: "#073642", base01: "#586E75", base00: "#657B83", base0: "#839496", base1: "#93A1A1",
  base2: "#EEE8D5", base3: "#FDF6E3", yellow: "#B58900", orange: "#CB4B16", red: "#DC322F", magenta: "#D33682",
  violet: "#6C71C4", blue: "#268BD2", cyan: "#2AA198", green: "#859900",
};
// Nord, Arctic Ice Studio: https://www.nordtheme.com/docs/colors-and-palettes (and nord3's
// brighter tone that its editor themes give comments).
const NORD = {
  nord0: "#2E3440", nord1: "#3B4252", nord2: "#434C5E", nord3: "#4C566A", nord3Bright: "#616E88", nord4: "#D8DEE9",
  nord5: "#E5E9F0", nord6: "#ECEFF4", nord7: "#8FBCBB", nord8: "#88C0D0", nord9: "#81A1C1", nord10: "#5E81AC",
  nord11: "#BF616A", nord12: "#D08770", nord13: "#EBCB8B", nord14: "#A3BE8C", nord15: "#B48EAD",
};
// Dracula: https://draculatheme.com/contribute (its palette, and the darker and lighter
// grounds its editor themes use).
const DRACULA = {
  background: "#282A36", darker: "#191A21", dark: "#21222C", light: "#343746", lighter: "#424450",
  currentLine: "#44475A", foreground: "#F8F8F2", comment: "#6272A4", cyan: "#8BE9FD", green: "#50FA7B",
  orange: "#FFB86C", pink: "#FF79C6", purple: "#BD93F9", red: "#FF5555", yellow: "#F1FA8C",
};
// Gruvbox, Pavel Pertsev (morhetz): https://github.com/morhetz/gruvbox
const GRUVBOX_DARK = {
  bg0h: "#1D2021", bg0: "#282828", bg0s: "#32302F", bg1: "#3C3836", bg2: "#504945", bg3: "#665C54", bg4: "#7C6F64",
  gray: "#928374", fg4: "#A89984", fg3: "#BDAE93", fg2: "#D5C4A1", fg1: "#EBDBB2", fg0: "#FBF1C7",
  red: "#FB4934", green: "#B8BB26", yellow: "#FABD2F", blue: "#83A598", purple: "#D3869B", aqua: "#8EC07C", orange: "#FE8019",
};
const GRUVBOX_LIGHT = {
  bg0h: "#F9F5D7", bg0: "#FBF1C7", bg0s: "#F2E5BC", bg1: "#EBDBB2", bg2: "#D5C4A1", bg3: "#BDAE93", bg4: "#A89984",
  gray: "#928374", fg4: "#7C6F64", fg3: "#665C54", fg2: "#504945", fg1: "#3C3836", fg0: "#282828",
  red: "#9D0006", green: "#79740E", yellow: "#B57614", blue: "#076678", purple: "#8F3F71", aqua: "#427B58", orange: "#AF3A03",
};
// Catppuccin: https://github.com/catppuccin/palette
const LATTE = {
  rosewater: "#DC8A78", flamingo: "#DD7878", pink: "#EA76CB", mauve: "#8839EF", red: "#D20F39", maroon: "#E64553",
  peach: "#FE640B", yellow: "#DF8E1D", green: "#40A02B", teal: "#179299", sky: "#04A5E5", sapphire: "#209FB5",
  blue: "#1E66F5", lavender: "#7287FD", text: "#4C4F69", subtext1: "#5C5F77", subtext0: "#6C6F85", overlay2: "#7C7F93",
  overlay1: "#8C8FA1", overlay0: "#9CA0B0", surface2: "#ACB0BE", surface1: "#BCC0CC", surface0: "#CCD0DA",
  base: "#EFF1F5", mantle: "#E6E9EF", crust: "#DCE0E8",
};
const MOCHA = {
  rosewater: "#F5E0DC", flamingo: "#F2CDCD", pink: "#F5C2E7", mauve: "#CBA6F7", red: "#F38BA8", maroon: "#EBA0AC",
  peach: "#FAB387", yellow: "#F9E2AF", green: "#A6E3A1", teal: "#94E2D5", sky: "#89DCEB", sapphire: "#74C7EC",
  blue: "#89B4FA", lavender: "#B4BEFE", text: "#CDD6F4", subtext1: "#BAC2DE", subtext0: "#A6ADC8", overlay2: "#9399B2",
  overlay1: "#7F849C", overlay0: "#6C7086", surface2: "#585B70", surface1: "#45475A", surface0: "#313244",
  base: "#1E1E2E", mantle: "#181825", crust: "#11111B",
};
// One Dark, Atom's: https://github.com/atom/atom/tree/master/packages/one-dark-syntax and
// one-dark-ui (its grounds and words).
const ONE_DARK = {
  level3: "#181A1F", level2: "#21252B", background: "#282C34", highlight: "#2C313A", guide: "#3B4048",
  selection: "#3E4451", gutter: "#636D83", mono1: "#ABB2BF", mono2: "#828997", mono3: "#5C6370",
  text: "#9DA5B4", textHighlight: "#D7DAE0", cyan: "#56B6C2", blue: "#61AFEF", purple: "#C678DD", green: "#98C379",
  red: "#E06C75", orange: "#D19A66", yellow: "#E5C07B",
};
// Tokyo Night, enkia: https://github.com/enkia/tokyo-night-vscode-theme (its palette: the
// Night ground, Storm's, and the terminal's black; its words and comments).
const TOKYO_NIGHT = {
  sidebar: "#16161E", night: "#1A1B26", storm: "#24283B", terminalBlack: "#414868", comment: "#565F89",
  fg: "#C0CAF5", fgDark: "#A9B1D6", fgDarker: "#9AA5CE", blue: "#7AA2F7", cyan: "#7DCFFF", magenta: "#BB9AF7",
  green: "#9ECE6A", teal: "#73DACA", yellow: "#E0AF68", orange: "#FF9E64", red: "#F7768E",
};

/**
 * One known scheme in light or dark, as Material's roles: `grounds` its six grounds from the
 * lowest to the highest (surfaceContainerLowest, surface, …Low, container, …High, …Highest),
 * `on` and `variant` its words and its quiet words, `outline` its grey, `outlineVariant` a thin
 * edge, `accent` its signature colour and `onAccent` what is written on it, `found` the
 * colour of what a search led to (its green, as the gold's tertiary is), `error` its red,
 * `inverse` its ground and words the other way round (the toast).
 */
function known({ dark, grounds, on, variant, outline, outlineVariant, accent, onAccent, found, error, inverse }) {
  const [lowest, surface, low, container, high, highest] = grounds;
  // Containers: the colour over the scheme's ground, its words between the colour and the
  // scheme's own words.
  const over = (colour, share) => mix(colour, surface, share);
  const strong = dark ? 0.32 : 0.22;
  const calm = dark ? 0.2 : 0.14;
  const secondary = calmer(accent, 0.5);
  const roles = {
    primary: accent, onPrimary: onAccent,
    primaryContainer: over(accent, strong), onPrimaryContainer: mix(accent, on, 0.45),
    inversePrimary: toned(accent, dark ? -30 : 30),
    secondary, onSecondary: onAccent,
    secondaryContainer: over(accent, calm), onSecondaryContainer: on,
    tertiary: found, onTertiary: onAccent,
    tertiaryContainer: over(found, strong), onTertiaryContainer: mix(found, on, 0.45),
    background: surface, onBackground: on, surface, onSurface: on,
    surfaceVariant: highest, onSurfaceVariant: variant, surfaceTint: accent,
    inverseSurface: inverse[0], inverseOnSurface: inverse[1],
    error, onError: onAccent, errorContainer: over(error, strong), onErrorContainer: mix(error, on, 0.45),
    outline, outlineVariant, scrim: "#000000",
    surfaceBright: dark ? highest : surface, surfaceDim: dark ? surface : highest,
    surfaceContainer: container, surfaceContainerHigh: high, surfaceContainerHighest: highest,
    surfaceContainerLow: low, surfaceContainerLowest: lowest,
  };
  return { roles, inChat: null };
}

const S = SOLARIZED;
const G = GRUVBOX_DARK;
const g = GRUVBOX_LIGHT;
const D = DRACULA;
const N = NORD;
const O = ONE_DARK;
const T = TOKYO_NIGHT;
// The themes the settings offer after smaltino's own, by their makers' names, with which
// signature colour is their accent.
const KNOWN = [
  {
    id: "solarized", name: "Solarized", names: ["Solarized Light", "Solarized Dark"], accent: "blue",
    light: known({
      dark: false, grounds: [S.base3, S.base3, mix(S.base2, S.base3, 0.33), mix(S.base2, S.base3, 0.66), S.base2, mix(S.base1, S.base2, 0.25)],
      on: S.base02, variant: S.base01, outline: S.base00, outlineVariant: mix(S.base1, S.base2, 0.5),
      accent: S.blue, onAccent: S.base3, found: S.green, error: S.red, inverse: [S.base02, S.base2],
    }),
    dark: known({
      dark: true, grounds: [S.base03, S.base03, mix(S.base02, S.base03, 0.33), mix(S.base02, S.base03, 0.66), S.base02, mix(S.base01, S.base02, 0.25)],
      on: S.base2, variant: S.base1, outline: S.base01, outlineVariant: mix(S.base01, S.base02, 0.5),
      accent: S.blue, onAccent: S.base03, found: S.green, error: S.red, inverse: [S.base2, S.base02],
    }),
  },
  {
    id: "gruvbox", name: "Gruvbox", names: ["Gruvbox Light", "Gruvbox Dark"], accent: "orange",
    light: known({
      dark: false, grounds: [g.bg0h, g.bg0, mix(g.bg0, g.bg0s, 0.5), g.bg0s, g.bg1, mix(g.bg1, g.bg2, 0.5)],
      on: g.fg1, variant: g.fg3, outline: g.gray, outlineVariant: g.bg2,
      accent: g.orange, onAccent: g.bg0, found: g.green, error: g.red, inverse: [g.fg1, g.bg1],
    }),
    dark: known({
      dark: true, grounds: [G.bg0h, G.bg0, mix(G.bg0, G.bg0s, 0.5), G.bg0s, G.bg1, mix(G.bg1, G.bg2, 0.5)],
      on: G.fg1, variant: G.fg3, outline: G.gray, outlineVariant: G.bg2,
      accent: G.orange, onAccent: G.bg0, found: G.green, error: G.red, inverse: [G.fg1, G.bg1],
    }),
  },
  {
    id: "catppuccin", name: "Catppuccin", names: ["Catppuccin Latte", "Catppuccin Mocha"], accent: "mauve",
    light: known({
      dark: false, grounds: [LATTE.base, LATTE.base, mix(LATTE.base, LATTE.mantle, 0.5), LATTE.mantle, LATTE.crust, LATTE.surface0],
      on: LATTE.text, variant: LATTE.subtext1, outline: LATTE.overlay1, outlineVariant: LATTE.surface1,
      accent: LATTE.mauve, onAccent: LATTE.base, found: LATTE.green, error: LATTE.red, inverse: [LATTE.text, LATTE.base],
    }),
    dark: known({
      dark: true, grounds: [MOCHA.crust, MOCHA.base, mix(MOCHA.base, MOCHA.surface0, 0.66), mix(MOCHA.base, MOCHA.surface0, 0.33), MOCHA.surface0, MOCHA.surface1],
      on: MOCHA.text, variant: MOCHA.subtext0, outline: MOCHA.overlay0, outlineVariant: MOCHA.surface1,
      accent: MOCHA.mauve, onAccent: MOCHA.crust, found: MOCHA.green, error: MOCHA.red, inverse: [MOCHA.text, MOCHA.base],
    }),
  },
  {
    id: "nord", name: "Nord", names: ["Nord"], accent: "nord8, frost",
    dark: known({
      dark: true, grounds: [toned(N.nord0, -3), N.nord0, mix(N.nord0, N.nord1, 0.5), N.nord1, N.nord2, N.nord3],
      on: N.nord6, variant: N.nord4, outline: N.nord3Bright, outlineVariant: N.nord3,
      accent: N.nord8, onAccent: N.nord0, found: N.nord14, error: N.nord11, inverse: [N.nord4, N.nord0],
    }),
  },
  {
    id: "dracula", name: "Dracula", names: ["Dracula"], accent: "purple",
    dark: known({
      dark: true, grounds: [D.dark, D.background, mix(D.background, D.light, 0.5), D.light, D.lighter, D.currentLine],
      on: D.foreground, variant: mix(D.foreground, D.comment, 0.55), outline: D.comment, outlineVariant: D.currentLine,
      accent: D.purple, onAccent: D.background, found: D.green, error: D.red, inverse: [D.foreground, D.background],
    }),
  },
  {
    id: "one-dark", name: "One Dark", names: ["One Dark"], accent: "blue",
    dark: known({
      dark: true, grounds: [O.level2, O.background, O.highlight, mix(O.highlight, O.selection, 0.5), O.selection, mix(O.selection, O.mono3, 0.6)],
      on: O.textHighlight, variant: O.text, outline: O.gutter, outlineVariant: O.guide,
      accent: O.blue, onAccent: O.background, found: O.green, error: O.red, inverse: [O.mono1, O.background],
    }),
  },
  {
    id: "tokyo-night", name: "Tokyo Night", names: ["Tokyo Night"], accent: "blue",
    dark: known({
      dark: true, grounds: [T.sidebar, T.night, mix(T.night, T.storm, 0.5), T.storm, mix(T.storm, T.terminalBlack, 0.4), mix(T.storm, T.terminalBlack, 0.7)],
      on: T.fg, variant: T.fgDarker, outline: T.comment, outlineVariant: T.terminalBlack,
      accent: T.blue, onAccent: T.night, found: T.green, error: T.red, inverse: [T.fg, T.night],
    }),
  },
];

// The conversation of a known scheme is the scheme's own: its grounds and words, one's own
// messages a step beyond everyone else's, one that names the user on the accent's container.
function withChat({ roles, inChat }) {
  return {
    roles,
    inChat: inChat ?? {
      ...Object.fromEntries(IN_CHAT.filter((role) => role in roles).map((role) => [role, roles[role]])),
      own: roles.surfaceContainerHighest, mention: roles.primaryContainer,
    },
  };
}

// ── The pairs every theme holds to ───────────────────────────────────────────────────────

const PAIRS = JSON.parse(readFileSync(new URL("../../scripts/theme/pairs.json", import.meta.url)));
const read = (scheme, role) => (role.startsWith("in.") ? scheme.inChat[role.slice(3)] : scheme.roles[role]);
const write = (scheme, role, value) => {
  if (role.startsWith("in.")) scheme.inChat[role.slice(3)] = value;
  else scheme.roles[role] = value;
};
const failures = (scheme) =>
  [...PAIRS.text.map((pair) => [...pair, 4.5]), ...PAIRS.edge.map((pair) => [...pair, 3]), ...PAIRS.apart.map((pair) => [...pair, 1.2])].flatMap(([fore, grounds, least]) =>
    grounds.map((ground) => ({ fore, ground, least, ratio: contrast(read(scheme, fore), read(scheme, ground)) })).filter((pair) => pair.ratio < least),
  );
/** The grounds that move where words on them fall short (pairs.json's `moving`). */
const MOVING = new Set(PAIRS.moving);
/** What is written on a filled colour or a container: made for it, it moves and not its ground. */
const ownWords = (fore) => /^on(Primary|Secondary|Tertiary|Error)/.test(fore);
/**
 * The role that moves for a pair that falls short: a ground that moves (unless what falls short
 * on it is its own words), else what is on it.
 */
const mover = (pair) => (MOVING.has(pair.ground) && !ownWords(pair.fore) ? pair.ground : pair.fore);

/**
 * Moves each role that falls short of a pair: its tone away from the grounds it lies on (to
 * the light where they are dark), its hue kept, until every pair holds. Says what it moved.
 * Roles that the conversation takes from the theme move with it. A ground that moves (a found
 * or a mention message's) goes away from the words that fall short on it instead (darker under
 * light words), as far as it must and no further, still apart from the conversation's ground.
 * A round moves one role, so there are as many rounds as there are pairs.
 */
function holding(label, scheme, said) {
  for (let round = 0; round < PAIRS.text.length + PAIRS.edge.length + PAIRS.apart.length; round++) {
    const short = failures(scheme);
    if (short.length === 0) return scheme;
    // The words first, on the grounds that stay; then the grounds that move.
    const role = short.map(mover).find((one) => !MOVING.has(one)) ?? mover(short[0]);
    if (MOVING.has(role)) {
      groundHolding(label, scheme, role, short, said);
      continue;
    }
    const fore = role;
    const grounds = short.filter((pair) => mover(pair) === fore).map((pair) => pair.ground);
    const darkGrounds = grounds.every((ground) => luminance(read(scheme, ground)) < 0.18);
    const before = read(scheme, fore);
    const holds = (colour) => {
      const trial = { roles: { ...scheme.roles }, inChat: { ...scheme.inChat } };
      write(trial, fore, colour);
      return !failures(trial).some((pair) => mover(pair) === fore);
    };
    // What is written on a filled colour or a container takes the scheme's own ground or words
    // first, where one of them holds; else, as any other role (the words and the quiet words on
    // the grounds too, which stay apart), its tone is moved.
    let now = ownWords(fore) ? [scheme.roles.surface, scheme.roles.onSurface].find(holds) : undefined;
    for (let step = 1; !now && step <= 100; step++) {
      const trial = toned(before, darkGrounds ? step : -step);
      if (holds(trial) || step === 100) now = trial;
    }
    const worst = Math.min(...short.filter((pair) => mover(pair) === fore).map((pair) => pair.ratio));
    write(scheme, fore, now);
    // A known scheme's conversation is the scheme: the same role there moves too.
    if (!fore.startsWith("in.") && scheme.inChat[fore] === before) scheme.inChat[fore] = now;
    if (fore.startsWith("in.") && scheme.roles[fore.slice(3)] === before && scheme.known) scheme.roles[fore.slice(3)] = now;
    const after = Math.min(...grounds.map((ground) => contrast(now, read(scheme, ground))));
    said.push(`${label}: ${fore} ${before} → ${now} (on ${grounds.join(", ")}: ${worst.toFixed(2)} → ${after.toFixed(2)})`);
  }
  const short = failures(scheme);
  if (short.length > 0) {
    for (const pair of short) console.error(`${label}: ${pair.fore} on ${pair.ground} is ${pair.ratio.toFixed(2)}:1, under ${pair.least}`);
    process.exit(1);
  }
  return scheme;
}

/**
 * Moves `ground`, one of the grounds that move, until every pair it is in holds: its tone away
 * from the words that fall short on it (darker where they are lighter), or, where only its
 * distance from the conversation's ground falls short, away from that; its hue kept. Says
 * what it moved; one that cannot be made to hold is left for `holding` to stop the run.
 */
function groundHolding(label, scheme, ground, short, said) {
  const involved = (pair) => pair.ground === ground || pair.fore === ground;
  const mine = short.filter((pair) => mover(pair) === ground);
  const before = read(scheme, ground);
  const on = mine.filter((pair) => pair.ground === ground);
  const from = on.length > 0 ? read(scheme, on[0].fore) : read(scheme, mine[0].ground);
  const darker = luminance(from) > luminance(before);
  const holds = (colour) => {
    const trial = { roles: { ...scheme.roles }, inChat: { ...scheme.inChat } };
    write(trial, ground, colour);
    return !failures(trial).some(involved);
  };
  let now;
  for (let step = 1; !now && step <= 100; step++) {
    const trial = toned(before, darker ? -step : step);
    if (holds(trial)) now = trial;
  }
  if (!now) return;
  write(scheme, ground, now);
  const what = mine.map((pair) => `${pair.fore === ground ? pair.ground : pair.fore} ${pair.ratio.toFixed(2)} → ${contrast(read(scheme, pair.fore), read(scheme, pair.ground)).toFixed(2)}`);
  said.push(`${label}: ${ground} ${before} → ${now} (${what.join(", ")}; from ${read(scheme, "in.surface")} ${contrast(before, read(scheme, "in.surface")).toFixed(2)} → ${contrast(now, read(scheme, "in.surface")).toFixed(2)})`);
}

const adjusted = [];
const themes = [];
for (const accent of ACCENTS) {
  const light = holding(`smaltino ${accent.id} light`, tonalSpot(accent.seed, false), adjusted);
  const dark = holding(`smaltino ${accent.id} dark`, tonalSpot(accent.seed, true), adjusted);
  themes.push({ palette: "smaltino", accent: accent.id, light, dark });
}
for (const theme of KNOWN) {
  const one = (variant) => {
    if (!theme[variant]) return null;
    const scheme = withChat(theme[variant]);
    scheme.known = true;
    const label = theme.names[variant === "light" || theme.names.length === 1 ? 0 : 1];
    const held = holding(label, scheme, adjusted);
    // What stands for another role is that role as it was made to hold. (The mention's
    // ground as it was moved to hold, where it was: in the conversation alone.)
    Object.assign(held.roles, { background: held.roles.surface, onBackground: held.roles.onSurface, surfaceTint: held.roles.primary });
    held.inChat = { ...withChat({ roles: held.roles }).inChat, mention: held.inChat.mention };
    delete held.known;
    if (failures(held).length > 0) holding(label, held, adjusted);
    return held;
  };
  themes.push({ palette: theme.id, light: one("light"), dark: one("dark") });
}
// (The gold, as it comes, is the one the rest is compared with.)
const gold = themes[0];

// The names a person's colour is written in (hue.ts, Hues.kt, Palette.swift's Hue), on the
// conversation's ground: said where one falls short, as they are the same in every theme.
const HUE_INKS = { light: ["#005C45", "#0B55B3", "#6B2FC5", "#A80D55", "#8A3B00", "#00627A"], dark: ["#6FE0B5", "#8FBCFF", "#C3A3FF", "#FF9CC2", "#FFB980", "#7FD9EC"] };
const names = [];
for (const theme of themes) {
  for (const variant of ["light", "dark"]) {
    const scheme = theme[variant];
    if (!scheme) continue;
    for (const ink of HUE_INKS[variant]) {
      const ratio = contrast(ink, scheme.inChat.surface);
      if (ratio < 4.5) names.push(`${theme.palette}${theme.accent ? ` ${theme.accent}` : ""} ${variant}: a name in ${ink} on ${scheme.inChat.surface} is ${ratio.toFixed(2)}:1`);
    }
  }
}

// The accent on iOS's glass (pairs.json's `glass`), which no theme draws and the web and
// Android do not have: a sheet's Cancel and Done, on a capsule of glass from iOS 26 on, by
// night on a grey lighter than any surface. Primary as it is where it holds 4.5:1 on the
// glass; else its tone moved away from the glass, its hue kept, until it does. iOS's alone.
const glassy = [];
for (const theme of themes) {
  const label = `${theme.palette}${theme.accent ? ` ${theme.accent}` : ""}`;
  for (const variant of ["light", "dark"]) {
    const scheme = theme[variant];
    if (!scheme) continue;
    const glass = PAIRS.glass[variant];
    const primary = scheme.roles.primary;
    const away = luminance(primary) > luminance(glass) ? 1 : -1;
    let now = primary;
    for (let step = 1; contrast(now, glass) < 4.5; step++) {
      if (step > 100) {
        console.error(`${label} ${variant}: no tone of ${primary} holds 4.5:1 on the glass ${glass}`);
        process.exit(1);
      }
      now = toned(primary, away * step);
    }
    scheme.glassAccent = now;
    if (now !== primary) {
      glassy.push(`${label} ${variant}: primary ${primary} → ${now} (on ${glass}: ${contrast(primary, glass).toFixed(2)} → ${contrast(now, glass).toFixed(2)})`);
    }
  }
}

// The accent under iOS's own white words (pairs.json's `white`), which no theme draws and the
// web and Android do not have: iOS's calendar fills today, when it is the day chosen, with
// the accent and writes its digits over it in white, whatever the accent is. Primary as it is
// where white holds pairs.json's least (4.6:1) on it; else its tone moved darker, its hue
// kept, until white does: the lightest such tone, so that it stays near the accent. iOS's
// alone.
const whitened = [];
for (const theme of themes) {
  const label = `${theme.palette}${theme.accent ? ` ${theme.accent}` : ""}`;
  for (const variant of ["light", "dark"]) {
    const scheme = theme[variant];
    if (!scheme) continue;
    const { colour: white, least } = PAIRS.white;
    const primary = scheme.roles.primary;
    let now = primary;
    for (let step = 1; contrast(white, now) < least; step++) {
      if (step > 100) {
        console.error(`${label} ${variant}: no tone of ${primary} holds white ${white} at ${least}:1`);
        process.exit(1);
      }
      now = toned(primary, -step);
    }
    scheme.accentUnderWhite = now;
    if (now !== primary) {
      whitened.push(`${label} ${variant}: primary ${primary} → ${now} (under ${white}: ${contrast(white, primary).toFixed(2)} → ${contrast(white, now).toFixed(2)})`);
    }
  }
}

// Words under the web's state layers (pairs.json's `states`), which Android and iOS do not draw
// under a pointer: a button hovered lays a layer of its words' role at Material's hover share
// over the ground it stands on, and one pressed a layer of its words as they then are at the
// pressed share over that, or over the ground alone where nothing hovers. For each role in
// `states.words` (the accent's, the error's, a warning banner's and an error banner's
// actions), on every ground that role's words hold on (the text pairs): hovered, the role as
// it is where it holds pairs.json's least (4.55:1) under the hover's layer, else its tone moved
// away from the grounds, its hue kept, until it does; pressed, the same under the pressed
// layers. Where no tone of words on their own container holds (a banner's actions on its
// ground), that container moves away from them instead, a tone at a time, until one does, on
// all three platforms, so that the theme stays one. The web's alone otherwise (theme.css's
// --hover-<name> and --pressed-<name>).
const STATES = PAIRS.states;
const stateGrounds = (role) => [...new Set(PAIRS.text.filter(([fore]) => fore === role).flatMap(([, grounds]) => grounds))];
/** The role's words hovered and pressed, on its grounds as the scheme has them; or the state no tone of them holds in. */
function stateWords(scheme, role) {
  const words = read(scheme, role);
  const grounds = stateGrounds(role).map((ground) => read(scheme, ground));
  const hovered = grounds.map((ground) => mix(words, ground, STATES.hover));
  // Hovered: the role's own layer. Pressed: a layer of the words as they then are, over the
  // hover's and over the ground alone.
  const under = { hover: () => hovered, pressed: (colour) => [...hovered, ...grounds].map((ground) => mix(colour, ground, STATES.pressed)) };
  const lighter = [...grounds, ...hovered].map((ground) => luminance(words) > luminance(ground));
  if (lighter.some((one) => one !== lighter[0])) return { mixed: true };
  const made = { lighter: lighter[0], said: [] };
  for (const state of ["hover", "pressed"]) {
    const worst = (colour) => Math.min(...under[state](colour).map((ground) => contrast(colour, ground)));
    if (worst(toned(words, lighter[0] ? 100 : -100)) < STATES.least) return { ...made, stuck: state };
    let now = words;
    for (let step = 1; worst(now) < STATES.least; step++) now = toned(words, lighter[0] ? step : -step);
    made[state] = now;
    if (now !== words) made.said.push(`${role} ${words} → ${now} ${state === "hover" ? "hovered" : "pressed"} (on its grounds: ${worst(words).toFixed(2)} → ${worst(now).toFixed(2)})`);
  }
  return made;
}
const stated = [];
for (const theme of themes) {
  const label = `${theme.palette}${theme.accent ? ` ${theme.accent}` : ""}`;
  for (const variant of ["light", "dark"]) {
    const scheme = theme[variant];
    if (!scheme) continue;
    scheme.states = {};
    for (const role of Object.keys(STATES.words)) {
      const [ground, ...others] = stateGrounds(role);
      const was = read(scheme, ground);
      let made = stateWords(scheme, role);
      for (let step = 1; made.stuck && ownWords(role) && others.length === 0 && step <= 100; step++) {
        write(scheme, ground, toned(was, made.lighter ? -step : step));
        made = stateWords(scheme, role);
      }
      if (made.mixed || made.stuck) {
        console.error(
          made.mixed
            ? `${label} ${variant}: ${role} ${read(scheme, role)} is lighter than some of its grounds under the state layers and darker than others`
            : `${label} ${variant}: no tone of ${role} ${read(scheme, role)} holds ${STATES.least}:1 on its grounds ${made.stuck === "hover" ? "hovered" : "pressed"}`,
        );
        process.exit(1);
      }
      if (read(scheme, ground) !== was) stated.push(`${label} ${variant}: ${ground} ${was} → ${read(scheme, ground)} (no tone of ${role} held on it)`);
      scheme.states[role] = { hover: made.hover, pressed: made.pressed };
      for (const line of made.said) stated.push(`${label} ${variant}: ${line}`);
    }
  }
}

// ── What is written ─────────────────────────────────────────────────────────────────────

const kebab = (role) => role.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);
const lower = (hex) => hex.toLowerCase();
/** The custom properties of a scheme; with `except`, only those that differ from it. */
function properties(scheme, indent, except) {
  const lines = [];
  for (const role of ROLES) {
    if (!except || except.roles[role] !== scheme.roles[role]) lines.push(`${indent}--md-sys-color-${kebab(role)}: ${lower(scheme.roles[role])};`);
  }
  for (const role of IN_CHAT) {
    if (!except || except.inChat[role] !== scheme.inChat[role]) lines.push(`${indent}--in-chat-${kebab(role)}: ${lower(scheme.inChat[role])};`);
  }
  for (const [role, name] of Object.entries(STATES.words)) {
    for (const state of ["hover", "pressed"]) {
      if (!except || except.states[role][state] !== scheme.states[role][state]) lines.push(`${indent}--${state}-${name}: ${lower(scheme.states[role][state])};`);
    }
  }
  return lines.join("\n");
}
/** A theme's blocks: light, and dark as the browser is set unless light was chosen, or as chosen. */
function blocks(selector, theme, base) {
  const out = [];
  if (theme.light) {
    out.push(`${selector} {\n${properties(theme.light, "  ", base?.light)}\n}`);
    out.push(`@media (prefers-color-scheme: dark) {\n  ${selector}:not([data-theme="light"]) {\n${properties(theme.dark, "    ", base?.dark)}\n  }\n}`);
    out.push(`${selector}[data-theme="dark"] {\n${properties(theme.dark, "  ", base?.dark)}\n}`);
  } else {
    // Dark only: appearance.ts puts data-theme="dark" on the page with it.
    out.push(`${selector} {\n${properties(theme.dark, "  ")}\n}`);
  }
  return out.join("\n");
}
const css = [
  `/* Made by scripts/make-theme.sh: Material 3's colour roles, the conversation's own (--in-chat-*), and words while hovered and pressed (--hover-*, --pressed-*), for every theme, light and dark. Not written by hand.
   smaltino's own with the gold, as it comes; another of its accents by data-accent on <html>, a known colour scheme by data-palette (appearance.ts), dark as the browser is set unless light was chosen, or as chosen (data-theme). */`,
  blocks(":root", gold),
  ...themes.slice(1, ACCENTS.length).map((theme) => `/* smaltino with ${ACCENTS.find((a) => a.id === theme.accent).name.toLowerCase()} as the accent: only what differs from the gold. */\n${blocks(`:root[data-accent="${theme.accent}"]`, theme, gold)}`),
  ...themes.slice(ACCENTS.length).map((theme) => {
    const known = KNOWN.find((k) => k.id === theme.palette);
    return `/* ${known.names.join(" and ")}${theme.light ? "" : " (dark only)"}. */\n${blocks(`:root[data-palette="${theme.palette}"]`, theme)}`;
  }),
].join("\n");
writeFileSync(new URL("../../web/src/theme.css", import.meta.url), `${css}\n`);

// What the settings offer: each theme with the names it has, whether it comes in light, and a
// sample of its ground and accent in light and dark.
const sample = (scheme) => (scheme ? { ground: lower(scheme.roles.surface), accent: lower(scheme.roles.primary) } : null);
const offered = [
  { id: "smaltino", name: "Smaltino", light: true, sample: { light: sample(gold.light), dark: sample(gold.dark) } },
  ...KNOWN.map((theme) => {
    const made = themes.find((t) => t.palette === theme.id);
    return { id: theme.id, name: theme.name, light: Boolean(made.light), sample: { light: sample(made.light), dark: sample(made.dark) } };
  }),
];
const accents = ACCENTS.map((accent) => {
  const made = themes.find((t) => t.accent === accent.id);
  return { id: accent.id, name: accent.name, sample: { light: sample(made.light), dark: sample(made.dark) } };
});
writeFileSync(
  new URL("../../web/src/themes.ts", import.meta.url),
  `// Made by scripts/make-theme.sh: the themes the settings offer, and smaltino's accents, each with a
// sample of its ground and accent in light and dark (null where it has no light). Not written by hand.

export interface Sample {
  ground: string;
  accent: string;
}

export interface OfferedTheme {
  /** As the account keeps it, and as data-palette on <html> (theme.css). */
  id: string;
  /** As its makers spell it: not translated. */
  name: string;
  /** Whether it comes in light: those that do not are dark only. */
  light: boolean;
  sample: { light: Sample | null; dark: Sample };
}

export interface Accent {
  /** As the account keeps it, and as data-accent on <html> (theme.css). */
  id: string;
  /** In English, for t(). */
  name: string;
  sample: { light: Sample; dark: Sample };
}

export const THEMES: OfferedTheme[] = ${JSON.stringify(offered, null, 2)};

export const ACCENTS: Accent[] = ${JSON.stringify(accents, null, 2)};
`,
);

// Android: a ColorScheme for each theme in light and dark, and the conversation's own roles.
const ktName = (theme, variant) =>
  `${theme.palette.replace(/(^|-)([a-z])/g, (_, __, letter) => letter.toUpperCase())}${theme.accent ? theme.accent[0].toUpperCase() + theme.accent.slice(1) : ""}${variant === "light" ? "Light" : "Dark"}`;
const ktColour = (hex) => `Color(0xFF${hex.slice(1).toUpperCase()})`;
const ktScheme = (theme, variant) => {
  const scheme = theme[variant];
  const name = ktName(theme, variant);
  return `private val ${name} = ThemeColours(
    ${variant === "light" ? "lightColorScheme" : "darkColorScheme"}(
${ROLES.map((role) => `        ${role} = ${ktColour(scheme.roles[role])},`).join("\n")}
    ),
    InChatRoles(
${IN_CHAT.map((role) => `        ${role} = ${ktColour(scheme.inChat[role])},`).join("\n")}
    ),
)`;
};
const ktSchemes = themes.flatMap((theme) => ["light", "dark"].filter((variant) => theme[variant]).map((variant) => ktScheme(theme, variant)));
const ktSample = (s) => (s ? `Sample(${ktColour(s.ground.toUpperCase())}, ${ktColour(s.accent.toUpperCase())})` : "null");
writeFileSync(
  new URL("../../android/app/src/main/kotlin/net/oele/smaltino/ui/Colors.kt", import.meta.url),
  `package net.oele.smaltino.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color

// Made by scripts/make-theme.sh: Material 3's colour roles, and the conversation's own, for
// every theme in light and dark, the same as the web client's (web/src/theme.css) and iOS's
// (Theme.swift). Not written by hand.

/** The conversation's own roles (InChatColours, Theme.kt): Material's neutral ones by their names, and the grounds of one's own messages and of one that names the user. */
class InChatRoles(
${IN_CHAT.map((role) => `    val ${role}: Color,`).join("\n")}
)

/** A theme in light or in dark: Material's roles, and the conversation's own. */
class ThemeColours(val scheme: ColorScheme, val inChat: InChatRoles)

/** A theme's ground and accent, for a sample of it in the settings. */
class Sample(val ground: Color, val accent: Color)

/** A theme the settings offer: as the account keeps it, by its makers' name (not translated), whether it comes in light, and a sample of it in light (null where it has none) and dark. */
class OfferedTheme(val id: String, val name: String, val light: Boolean, val sampleLight: Sample?, val sampleDark: Sample)

/** One of smaltino's accents: as the account keeps it, in English for t(), and a sample in light and dark. */
class OfferedAccent(val id: String, val name: String, val sampleLight: Sample, val sampleDark: Sample)

object Themes {
    val offered = listOf(
${offered.map((theme) => `        OfferedTheme("${theme.id}", "${theme.name}", ${theme.light}, ${ktSample(theme.sample.light)}, ${ktSample(theme.sample.dark)}),`).join("\n")}
    )

    val accents = listOf(
${accents.map((accent) => `        OfferedAccent("${accent.id}", "${accent.name}", ${ktSample(accent.sample.light)}, ${ktSample(accent.sample.dark)}),`).join("\n")}
    )

    /** Whether \`theme\` comes in light; one not known is smaltino's own, which does. */
    fun hasLight(theme: String): Boolean = offered.firstOrNull { it.id == theme }?.light ?: true

    /** The colours of \`theme\` (smaltino's with \`accent\`), in light or dark; smaltino's own with the gold for a name not known. */
    fun colours(theme: String, accent: String, dark: Boolean): ThemeColours = when (theme) {
${themes.slice(ACCENTS.length).map((theme) => `        "${theme.palette}" -> ${theme.light ? `if (dark) ${ktName(theme, "dark")} else ${ktName(theme, "light")}` : ktName(theme, "dark")}`).join("\n")}
        else -> when (accent) {
${themes.slice(1, ACCENTS.length).map((theme) => `            "${theme.accent}" -> if (dark) ${ktName(theme, "dark")} else ${ktName(theme, "light")}`).join("\n")}
            else -> if (dark) ${ktName(gold, "dark")} else ${ktName(gold, "light")}
        }
    }
}

${ktSchemes.join("\n\n")}

// (After the themes: a file's values are made in the order they are written.)

/** smaltino's own with the gold, as it comes, in light: Material's roles. */
val LightColors: ColorScheme = ${ktName(gold, "light")}.scheme

/** smaltino's own with the gold, as it comes, in dark: Material's roles. */
val DarkColors: ColorScheme = ${ktName(gold, "dark")}.scheme
`,
);

// iOS: each role of each theme as a colour that is light by day and dark by night; Theme.<role>
// is the chosen theme's (Look.shared, Looks.swift), read where it is drawn, so that a view is
// drawn again when another is chosen.
const swiftName = (theme) =>
  `${theme.palette.replace(/-([a-z])/g, (_, letter) => letter.toUpperCase())}${theme.accent ? theme.accent[0].toUpperCase() + theme.accent.slice(1) : ""}`;
const swiftHex = (hex) => `0x${hex.slice(1).toUpperCase()}`;
const swiftPair = (theme, pick) => `Color(light: ${swiftHex(pick(theme.light ?? theme.dark))}, dark: ${swiftHex(pick(theme.dark))})`;
const swiftRoles = (theme) => `    static let ${swiftName(theme)} = ThemeRoles(
${ROLES.map((role) => `        ${role}: ${swiftPair(theme, (scheme) => scheme.roles[role])},`).join("\n")}
${IN_CHAT.map((role) => `        inChat${role[0].toUpperCase()}${role.slice(1)}: ${swiftPair(theme, (scheme) => scheme.inChat[role])},`).join("\n")}
        glassAccent: ${swiftPair(theme, (scheme) => scheme.glassAccent)},
        accentUnderWhite: ${swiftPair(theme, (scheme) => scheme.accentUnderWhite)}
    )`;
const swiftFields = [...ROLES, ...IN_CHAT.map((role) => `inChat${role[0].toUpperCase()}${role.slice(1)}`), "glassAccent", "accentUnderWhite"];
const swiftSample = (s) => (s ? `Sample(ground: ${swiftHex(s.ground.toUpperCase())}, accent: ${swiftHex(s.accent.toUpperCase())})` : "nil");
writeFileSync(
  new URL("../../ios/Smaltino/Theme.swift", import.meta.url),
  `import SwiftUI

// Made by scripts/make-theme.sh: Material 3's colour roles, and the conversation's own, for
// every theme in light and dark, the same as the web client's (web/src/theme.css) and
// Android's (ui/Colors.kt). Not written by hand. What the app draws in is named from these
// in Palette.swift.

/// Material 3's colour roles, by the names Compose gives them, of the theme chosen
/// (Look.shared): each light by day and dark by night (and in black).
enum Theme {
${ROLES.map((role) => `    static var ${role}: Color { ThemeRoles.chosen.${role} }`).join("\n")}
}

/// One theme's colours: Material's roles, the conversation's own (\`InChat\`), the accent on
/// iOS's glass (\`glassAccent\`, Palette.swift) and the accent under iOS's own white words
/// (\`accentUnderWhite\`, Palette.swift), each light by day and dark by night; a theme
/// that is dark only has its dark ones in both. (A class: the chosen one is handed out at every
/// colour drawn, by reference.)
final class ThemeRoles: Sendable {
${swiftFields.map((field) => `    let ${field}: Color`).join("\n")}

    init(
${swiftFields.map((field, at) => `        ${field}: Color${at === swiftFields.length - 1 ? "" : ","}`).join("\n")}
    ) {
${swiftFields.map((field) => `        self.${field} = ${field}`).join("\n")}
    }

    /// The colours of \`theme\` (smaltino's with \`accent\`); smaltino's own with the gold for a
    /// name not known.
    static func of(theme: String, accent: String) -> ThemeRoles {
        switch theme {
${themes.slice(ACCENTS.length).map((theme) => `        case "${theme.palette}": ${swiftName(theme)}`).join("\n")}
        default:
            switch accent {
${themes.slice(1, ACCENTS.length).map((theme) => `            case "${theme.accent}": ${swiftName(theme)}`).join("\n")}
            default: ${swiftName(gold)}
            }
        }
    }

    /// A theme's ground and accent, for a sample of it in the settings.
    struct Sample {
        let ground: UInt32
        let accent: UInt32
    }

    /// A theme the settings offer: as the account keeps it, by its makers' name (not
    /// translated), whether it comes in light, and a sample of it in light (nil where it has
    /// none) and dark.
    struct Offered: Identifiable {
        let id: String
        let name: String
        let light: Bool
        let sampleLight: Sample?
        let sampleDark: Sample
    }

    /// One of smaltino's accents: as the account keeps it, in English for t(), and a sample in
    /// light and dark.
    struct Accent: Identifiable {
        let id: String
        let name: String
        let sampleLight: Sample
        let sampleDark: Sample
    }

    static let offered: [Offered] = [
${offered.map((theme) => `        Offered(id: "${theme.id}", name: "${theme.name}", light: ${theme.light}, sampleLight: ${swiftSample(theme.sample.light)}, sampleDark: ${swiftSample(theme.sample.dark)}),`).join("\n")}
    ]

    static let accents: [Accent] = [
${accents.map((accent) => `        Accent(id: "${accent.id}", name: "${accent.name}", sampleLight: ${swiftSample(accent.sample.light)}, sampleDark: ${swiftSample(accent.sample.dark)}),`).join("\n")}
    ]

${themes.map(swiftRoles).join("\n\n")}
}
`,
);

// Every role of every theme, for scripts/check-theme.py.
writeFileSync(
  new URL("../../scripts/theme/themes.json", import.meta.url),
  `${JSON.stringify(
    themes.map((theme) => ({
      palette: theme.palette, accent: theme.accent ?? null,
      ...Object.fromEntries(["light", "dark"].filter((variant) => theme[variant]).map((variant) => [variant, { roles: theme[variant].roles, inChat: theme[variant].inChat, glassAccent: theme[variant].glassAccent, accentUnderWhite: theme[variant].accentUnderWhite, states: theme[variant].states }])),
    })),
    null,
    1,
  )}\n`,
);

for (const line of adjusted) console.log(`moved to hold: ${line}`);
for (const line of glassy) console.log(`on iOS's glass: ${line}`);
for (const line of whitened) console.log(`under iOS's white: ${line}`);
for (const line of stated) console.log(`under the web's state layers: ${line}`);
for (const line of names) console.log(`note: ${line}`);
console.log(`theme: ${themes.length} themes (smaltino with ${ACCENTS.length} accents, ${KNOWN.length} known schemes), ${ROLES.length} roles and ${IN_CHAT.length} of the conversation's, light and dark, for the web, Android and iOS`);
