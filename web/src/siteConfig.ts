/**
 * What whoever hosts this copy of the web app says about it, in `config.json` beside the page
 * (README, "Hosting the web app"). Every setting in it is optional, and so is the file: one
 * that is not there, is not JSON or says something of the wrong kind says nothing, and the
 * app goes on as it would without it. Nobody is told of it: it is the host's business.
 */
export type SiteConfig = {
  /**
   * The server the sign-in form suggests where this browser has not signed in before
   * (`default_server`): a server name such as `example.org`, or the address of one.
   */
  defaultServer?: string;
};

let loading: Promise<SiteConfig> | undefined;
let loaded: SiteConfig | undefined;

/**
 * Reads `config.json`, once for the page. Asked of the server each time the page loads
 * (`no-cache`: a copy the browser kept is used only where the server says it is still the
 * same), and never kept by the service worker, which handles no requests: a host's change
 * counts from the next load.
 */
export function loadSiteConfig(): Promise<SiteConfig> {
  // (Asked for as JSON, so that a server that answers every address with the page, as Vite's
  // development server does, says it has none instead.)
  loading ??= fetch(`${import.meta.env.BASE_URL}config.json`, { cache: "no-cache", headers: { Accept: "application/json" } })
    .then((answer) => (answer.ok ? (answer.json() as Promise<unknown>) : undefined))
    .then(readSiteConfig)
    .catch(() => ({}))
    .then((config) => (loaded = config));
  return loading;
}

/** What `config.json` said, where it has been read by now. */
export function siteConfigNow(): SiteConfig | undefined {
  return loaded;
}

/** What `config.json` says, from what it holds; anything of the wrong kind counts as not said. */
function readSiteConfig(said: unknown): SiteConfig {
  if (typeof said !== "object" || said === null || Array.isArray(said)) return {};
  const { default_server } = said as Record<string, unknown>;
  const server = typeof default_server === "string" ? default_server.trim() : "";
  return server ? { defaultServer: server } : {};
}
