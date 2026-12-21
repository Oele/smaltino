import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { ErrorBoundary } from "./ErrorBoundary";
// Roboto, Material's typeface, from this site itself: the site's policy allows no other.
import "@fontsource-variable/roboto/wght.css";
import "@fontsource-variable/roboto/wght-italic.css";
// And the others that can be chosen in the settings (fonts.ts): only their descriptions
// are loaded here, the files of one when it is chosen.
import "@fontsource-variable/roboto-flex/wght.css";
import "@fontsource-variable/roboto-serif/wght.css";
import "@fontsource-variable/roboto-serif/wght-italic.css";
import "@fontsource-variable/roboto-mono/wght.css";
import "@fontsource-variable/roboto-mono/wght-italic.css";
import "@fontsource-variable/inter/wght.css";
import "@fontsource-variable/inter/wght-italic.css";
import "@fontsource/vt323/400.css";
// The newer emoji, for devices whose own emoji font lacks them (scripts/emoji-font.py).
import "./emoji-font.css";
// Material 3's colour roles, made from the icon's gold (scripts/make-theme.sh).
import "./theme.css";
// The design system's spacing, corners, motion and elevation.
import "./tokens.css";
import "./styles.css";
import { keepUpToDate } from "./update";
import { loadSiteConfig } from "./siteConfig";
import { applyFonts } from "./fonts";
import { applyAppearance } from "./appearance";
import { applyTextSize } from "./textSize";

applyFonts();
applyAppearance();
applyTextSize();

// The rooms once chosen here for the reading view, which is gone: forgotten.
try {
  localStorage.removeItem("smaltino.reading");
} catch {
  // A browser that keeps nothing kept none.
}

keepUpToDate();
// What whoever hosts this copy of the app says about it (config.json), asked for at once: the
// sign-in form has it at hand when it opens.
void loadSiteConfig();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </StrictMode>,
);
