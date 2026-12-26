// The Rust core, running in a worker.
//
// Syncing, decrypting and the local databases all happen here, so that none of it can make
// the page stutter. The page talks to this file through messages only (index.ts is the
// other end): a numbered request per call, a numbered stream per listener.

import init, {
  allowPlainHttp,
  beginOauth,
  beginOauthAgain,
  beginSignup,
  beginSso,
  beginSsoAgain,
  Client as WasmClient,
  type OAuthSignIn,
  QrLogin,
  setRoomPage,
  signInWays,
  Stopper,
  type Subscription as WasmSubscription,
  type Timeline as WasmTimeline,
  useWords,
} from "../wasm/smaltino_web";
import { limitRequests } from "./patience";

limitRequests(self as unknown as { fetch: typeof fetch });

/** What the page asks for. */
export type Request = { id: number } & (
  // `words`: the table of the language the page speaks (i18n.ts), for what the core says itself;
  // `roomPage`: the room list's page, where a test set another (index.ts, ROOM_PAGE_KEY);
  // `plainHttp`: whether servers elsewhere than on this device may be on plain HTTP (index.ts).
  | { op: "init"; log: string | null; words: Record<string, string>; roomPage: number | null; plainHttp: boolean }
  | { op: "login"; args: [homeserver: string, username: string, password: string, deviceName: string] }
  | { op: "restore"; session: string }
  | { op: "loginAgain"; session: string; password: string }
  | { op: "signInWays"; homeserver: string }
  // `again`: the kept session of a device to sign in again as (see `Client.loginAgain`).
  | { op: "beginOauth"; attempt: number; create: boolean; homeserver: string; comesBackTo: string; home: string; sso: boolean; deviceName: string; again?: string }
  | { op: "cancelOauth"; attempt: number }
  | { op: "answersOauth"; attempt: number; cameBackWith: string }
  | { op: "finishOauth"; attempt: number; cameBackWith: string }
  | { op: "qrSignIn"; homeserver: string; home: string; listener: number }
  | { op: "qrGrant"; code?: number[]; listener: number }
  | { op: "qr"; method: string; args: unknown[] }
  | { op: "client"; method: string; args: unknown[] }
  // `stoppable`: a call that "stop" ends, by its listener's number, for as long as it goes on.
  | { op: "clientTelling"; method: string; args: unknown[]; listener: number; stoppable?: boolean }
  | { op: "stop"; listener: number }
  | { op: "subscribe"; method: string; args: unknown[]; listener: number }
  | { op: "subscription"; listener: number; method: string; args: unknown[] }
  | { op: "unsubscribe"; listener: number }
  | { op: "openTimeline"; roomId: string; listener: number; thread?: string; at?: string }
  | { op: "timeline"; handle: number; method: string; args: unknown[] }
  | { op: "timelineTelling"; handle: number; method: string; args: unknown[]; listener: number }
  | { op: "closeTimeline"; handle: number }
);

/**
 * What comes back: the outcome of a request, or a new value for a listener. A failure's
 * `name`, where the core gave its error one (`AddressTaken`), tells it apart from the rest.
 */
export type Reply = { id: number; ok: unknown } | { id: number; error: string; name?: string } | { event: number; value: unknown };

/** What the page needs to know about the signed-in device without asking again. */
export interface SignedIn {
  session: string;
  storeName: string;
  userId: string;
  deviceId: string;
}

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<Request>) => void) | null;
  postMessage(reply: Reply, transfer?: Transferable[]): void;
  smaltinoLog?: string;
};

let client: WasmClient | undefined;
/**
 * A sign-in at a server's own page that has begun and waits for the browser to come back; one
 * at a time, each by its number, so that a cancelled one has no say over the next.
 */
let signingIn: { attempt: number; flow?: OAuthSignIn } | undefined;
/** A QR sign-in under way, from either side: one at a time. */
let qrLogin: QrLogin | undefined;
/** What the core hands out for a stream of updates; some of them take calls of their own. */
const subscriptions = new Map<number, WasmSubscription | { free(): void }>();
const timelines = new Map<number, WasmTimeline>();
/** What stops the calls going on that can be stopped, by their listener's number. */
const stoppers = new Map<number, Stopper>();
/**
 * The streams (subscriptions and timelines) the page has asked for and not ended, by number:
 * only these are sent what the core tells them. One that takes a moment to begin (it reads the
 * store first) can be ended before the core has it going, by what asked for it going again at
 * once; it is then ended as soon as the core hands it out, and nothing it was told meanwhile
 * goes to the page. (The end came first and found nothing to end, and the stream ran for as
 * long as the worker lived.)
 */
const open = new Set<number>();

/** Stops what the core handed out for a stream. */
function end(stream: { close?(): void; free(): void } | undefined): void {
  // Closed where it can be, not freed: freeing throws while one of its calls is still running.
  if (stream?.close) stream.close();
  else stream?.free();
}

/** The lock this worker holds the stores by; public/sw.js takes it to read a message with no page open. */
const STORES = "smaltino.stores";

/**
 * Takes the stores of this site (the databases with the devices' keys) for as long as this
 * worker lives, before anything opens them. The service worker reads a message with the core
 * only while nobody holds them, and holds them itself meanwhile (public/sw.js): the two never
 * have them open at once, which would have each write over what the other wrote. Held here,
 * in the worker that opens them, rather than by the page: the lock goes when the worker has
 * stopped, not a moment before. Should the service worker hold them, this waits until it is
 * done, some seconds at most.
 */
async function holdStores(): Promise<void> {
  if (!("locks" in navigator)) return;
  await new Promise<void>((held) => {
    void navigator.locks.request(STORES, () => {
      held();
      // Held for as long as this promise is pending: for as long as the worker lives.
      return new Promise(() => {});
    });
  });
}

function signedIn(inner: WasmClient): SignedIn {
  client = inner;
  return { session: inner.session, storeName: inner.storeName, userId: inner.userId, deviceId: inner.deviceId };
}

/**
 * The words of the language the page speaks, by English wording (i18n.ts): handed to the core,
 * and for what this worker says itself, as the core would (`said`).
 */
let words: Record<string, string> = {};

/** A text of the core's, which the page knows by its words, in the page's language. */
function said(text: string): string {
  return Object.hasOwn(words, text) ? words[text]! : text;
}

function theClient(): WasmClient {
  if (!client) throw new Error(said("not signed in"));
  return client;
}

/** Calls a method of the core by name. Which names exist is index.ts's business. */
function invoke(target: object, method: string, args: unknown[]): unknown {
  const callable = (target as Record<string, unknown>)[method];
  if (typeof callable !== "function") throw new Error(`the core has no ${method}`);
  return callable.apply(target, args);
}

async function handle(request: Request): Promise<unknown> {
  const publish = (listener: number) => (value: unknown) => scope.postMessage({ event: listener, value });
  /** As `publish`, for a stream: for as long as it is open. */
  const stream = (listener: number) => {
    open.add(listener);
    return (value: unknown) => open.has(listener) && scope.postMessage({ event: listener, value });
  };
  /** What the core hands out for a stream once it has it going; undefined where the page has ended it meanwhile, which ends it. */
  const begun = async <T extends { close?(): void; free(): void }>(listener: number, begin: () => Promise<T>): Promise<T | undefined> => {
    let made: T;
    try {
      made = await begin();
    } catch (e) {
      open.delete(listener);
      throw e;
    }
    if (open.has(listener)) return made;
    end(made);
    return undefined;
  };
  switch (request.op) {
    case "init":
      // The core reads its log filter from here when it starts; a worker has no localStorage.
      if (request.log) scope.smaltinoLog = request.log;
      words = request.words;
      await Promise.all([init(), holdStores()]);
      useWords(words);
      allowPlainHttp(request.plainHttp);
      if (request.roomPage) setRoomPage(request.roomPage);
      return undefined;
    case "login":
      return signedIn(await WasmClient.login(...request.args));
    case "signInWays":
      return signInWays(request.homeserver);
    case "beginOauth": {
      if (request.create && (request.sso || request.again !== undefined)) {
        throw new Error("account creation requires a fresh OAuth sign-in");
      }
      signingIn?.flow?.free();
      signingIn = { attempt: request.attempt };
      let flow: OAuthSignIn;
      if (request.again !== undefined) {
        flow = request.sso
          ? await beginSsoAgain(request.again, request.comesBackTo)
          : await beginOauthAgain(request.again, request.comesBackTo, request.home);
      } else if (request.create) {
        flow = await beginSignup(request.homeserver, request.comesBackTo, request.home);
      } else {
        flow = request.sso
          ? await beginSso(request.homeserver, request.comesBackTo, request.deviceName)
          : await beginOauth(request.homeserver, request.comesBackTo, request.home);
      }
      if (signingIn?.attempt !== request.attempt) {
        flow.free();
        throw new Error("sign-in cancelled");
      }
      signingIn.flow = flow;
      return flow.url();
    }
    case "cancelOauth":
      if (signingIn?.attempt === request.attempt) {
        signingIn.flow?.free();
        signingIn = undefined;
      }
      return undefined;
    case "answersOauth":
      return signingIn?.attempt === request.attempt && !!signingIn.flow?.answers(request.cameBackWith);
    case "finishOauth": {
      if (signingIn?.attempt !== request.attempt || !signingIn.flow) throw new Error("no matching sign-in");
      const begun = signingIn.flow;
      signingIn = undefined;
      return signedIn(await begun.finish(request.cameBackWith));
    }
    case "qrSignIn": {
      // As a new device, showing a code. Beginning again lets go of the one before.
      const login = (qrLogin = new QrLogin());
      return signedIn(await login.signInShowing(request.homeserver, request.home, publish(request.listener)));
    }
    case "qrGrant": {
      // As the device signed in: showing a code, or with one scanned.
      const login = (qrLogin = new QrLogin());
      return request.code
        ? theClient().grantScanned(login, new Uint8Array(request.code), publish(request.listener))
        : theClient().grantShowing(login, publish(request.listener));
    }
    case "qr":
      if (!qrLogin) throw new Error("no QR sign-in was begun");
      return invoke(qrLogin, request.method, request.args);
    case "restore":
      return signedIn(await WasmClient.restore(request.session));
    case "loginAgain":
      return signedIn(await WasmClient.loginAgain(request.session, request.password));
    case "client":
      return invoke(theClient(), request.method, request.args);
    case "clientTelling": {
      // A call that tells how far it has come as it goes (exporting a conversation).
      if (!request.stoppable) return invoke(theClient(), request.method, [...request.args, publish(request.listener)]);
      const stopper = new Stopper();
      stoppers.set(request.listener, stopper);
      try {
        return await invoke(theClient(), request.method, [...request.args, stopper, publish(request.listener)]);
      } finally {
        stoppers.delete(request.listener);
        stopper.free();
      }
    }
    case "stop":
      // (Of one that is over: too late.)
      return stoppers.get(request.listener)?.stop() ?? false;
    case "subscribe": {
      // (Awaited: what is subscribed to may take a moment to begin, as joining a call does.)
      const updates = stream(request.listener);
      const made = await begun(
        request.listener,
        async () => (await invoke(theClient(), request.method, [...request.args, updates])) as WasmSubscription,
      );
      if (made) subscriptions.set(request.listener, made);
      return undefined;
    }
    case "subscription": {
      const subscription = subscriptions.get(request.listener);
      if (!subscription) throw new Error("this subscription has ended");
      return invoke(subscription, request.method, request.args);
    }
    case "unsubscribe": {
      // (One still beginning is ended as it begins.)
      open.delete(request.listener);
      end(subscriptions.get(request.listener) as { close?(): void; free(): void } | undefined);
      subscriptions.delete(request.listener);
      return undefined;
    }
    case "openTimeline": {
      // What changed, not the whole list every time: the page makes the list (index.ts).
      const changes = stream(request.listener);
      const opened = await begun(
        request.listener,
        () =>
          request.thread
            ? theClient().openThreadChanges(request.roomId, request.thread, changes)
            : request.at
              ? theClient().openTimelineAtChanges(request.roomId, request.at, changes)
              : theClient().openTimelineChanges(request.roomId, changes),
      );
      if (opened) timelines.set(request.listener, opened);
      return undefined;
    }
    case "timeline": {
      const timeline = timelines.get(request.handle);
      if (!timeline) throw new Error(said("this timeline is closed"));
      return invoke(timeline, request.method, request.args);
    }
    case "timelineTelling": {
      // A call that tells how it goes in each room as it comes (forwarding to several).
      const timeline = timelines.get(request.handle);
      if (!timeline) throw new Error(said("this timeline is closed"));
      return invoke(timeline, request.method, [...request.args, publish(request.listener)]);
    }
    case "closeTimeline":
      // Closed, not freed: freeing throws while one of its calls is still running. (One still
      // opening is closed as it opens.)
      open.delete(request.handle);
      timelines.get(request.handle)?.close();
      timelines.delete(request.handle);
      return undefined;
  }
}

scope.onmessage = ({ data: request }) => {
  handle(request).then(
    (ok) => {
      // Bytes are handed over, not copied.
      const bytes = ok instanceof Object && "bytes" in ok ? ok.bytes : ok;
      const transfer = bytes instanceof Uint8Array ? [bytes.buffer] : [];
      scope.postMessage({ id: request.id, ok }, transfer);
    },
    (error) =>
      scope.postMessage({
        id: request.id,
        error: error instanceof Error ? error.message : String(error),
        name: error instanceof Error && error.name !== "Error" ? error.name : undefined,
      }),
  );
};
