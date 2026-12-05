// Time limits for the core's requests to the server, in the worker.
//
// In a browser the SDK sends every request without a limit (its own applies only outside
// the browser). The sync is a long poll: the server answers within half a minute, with
// news or without. A poll whose connection died unnoticed, as happens while a laptop
// sleeps, is never answered and never fails, and nothing new arrives until the page is
// loaded again. So a sync request that has waited far longer than the server lets it is
// given up, which the core takes as a lost connection: it tries again. And when the clock
// has leapt, the machine slept or the page was frozen, and every poll under way is given
// up at once instead of after the rest of its time (and every request below too).
//
// The same holds for a page of a room's history (and for the events around one, and a
// thread's), which a server answers in a moment: a conversation asks for the next page only
// once the one under way is answered, so one that never was left it standing still, with
// whatever little it showed, until the page was loaded again. Given up, it fails, and the
// conversation tries again (RoomView.tsx).

/** The server answers a poll within 30 seconds; this leaves room for a slow network. */
const POLL_LIMIT = 75_000;
/** A page of history comes in a second or two; a server slow to find it may take this long. */
const HISTORY_LIMIT = 45_000;
/** How often the clock is looked at, and how far it may be off before that is a leap. */
const LOOK_EVERY = 5_000;
const LEAP = 20_000;

const limited = new Set<AbortController>();

/** How long a request to `address` may take, if it is one that is given a limit. */
function limitFor(address: string): { ms: number; what: string } | undefined {
  if (/\/sync(\?|$)/.test(address)) return { ms: POLL_LIMIT, what: "a sync request" };
  // (A room's ID in the path is escaped, so that it holds no slash.)
  if (/\/rooms\/[^/?]+\/(messages|context\/|relations\/)/.test(address)) return { ms: HISTORY_LIMIT, what: "a request for history" };
  return undefined;
}

/** Puts the limits on `fetch` for everything in this worker. Call once, before the core starts. */
export function limitRequests(scope: { fetch: typeof fetch }) {
  const plain = scope.fetch.bind(scope);
  scope.fetch = async (input, init) => {
    const address = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const limit = limitFor(address);
    if (!limit) return plain(input, init);
    const given = init?.signal ?? (input instanceof Request ? input.signal : undefined);
    const ours = new AbortController();
    // The core gives a request up by its own signal, when the sync is stopped.
    given?.addEventListener("abort", () => ours.abort(given.reason), { once: true });
    if (given?.aborted) ours.abort(given.reason);
    const timer = setTimeout(() => ours.abort(new DOMException(`no answer to ${limit.what}`, "TimeoutError")), limit.ms);
    limited.add(ours);
    try {
      const response = await plain(input, { ...init, signal: ours.signal });
      // The answer's body is read later, under the same signal: the limit covers that too.
      const body = [101, 204, 205, 304].includes(response.status) ? null : await response.arrayBuffer();
      const read = new Response(body, { status: response.status, statusText: response.statusText, headers: response.headers });
      // A response made here has no address, and the core asks for it.
      Object.defineProperty(read, "url", { value: response.url });
      return read;
    } finally {
      clearTimeout(timer);
      limited.delete(ours);
    }
  };

  let seen = Date.now();
  setInterval(() => {
    const now = Date.now();
    if (now - seen > LOOK_EVERY + LEAP) {
      for (const request of [...limited]) request.abort(new DOMException("the machine was asleep", "TimeoutError"));
    }
    seen = now;
  }, LOOK_EVERY);
}
