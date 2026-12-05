import { useEffect, useState } from "react";
import type { Client, LocationShare } from "./core";

// Sharing one's place as it changes (live location): the rooms it is shared in come from
// the core (what the account's state says, so after a reload too); while there are any, the
// browser is asked to follow the place, and each new one goes to each of those rooms. Only
// while the page is open: a browser follows no place for a page that is closed. As on
// Android, where a service of its own does this.

/** The least time between two places sent to one room, so that a walk is not a flood. */
const AT_MOST_EVERY = 10_000;

/** Durations a share may be started for, in minutes: as Element offers them. */
export const SHARE_FOR = [15, 60, 480] as const;

type Listener = (shares: LocationShare[]) => void;

/** Where the device is, and how far off that may be, in metres. */
type Here = { latitude: number; longitude: number; accuracy: number };

/** The shares of one signed-in account, and the following of the place while there are any. */
export class LocationSharing {
  private shares: LocationShare[] = [];
  private readonly listeners = new Set<Listener>();
  private watch: number | undefined;
  private ending: ReturnType<typeof setTimeout> | undefined;
  private readonly sentAt = new Map<string, number>();
  /** Where the device was last said to be, and the places held back to go when they may. */
  private latest: Here | undefined;
  private readonly held = new Map<string, ReturnType<typeof setTimeout>>();
  /** Why the place cannot be followed, where the browser said so. */
  problem: string | undefined;

  constructor(private readonly client: Client) {}

  /** The rooms the place is shared in now. */
  get current(): LocationShare[] {
    return this.shares;
  }

  subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** Starts sharing in a room for `minutes`, and sends the place at once where it is known. */
  async start(roomId: string, minutes: number, here?: Here) {
    await this.client.startSharingLocation(roomId, minutes);
    this.sentAt.delete(roomId);
    if (here) {
      this.latest = here;
      await this.send(roomId, here);
    }
    await this.refresh();
  }

  async stop(roomId: string) {
    await this.client.stopSharingLocation(roomId);
    await this.refresh();
  }

  /** Asks the core where the place is shared, and follows it while it is anywhere. */
  async refresh() {
    let shares: LocationShare[];
    try {
      shares = await this.client.sharingLocation();
    } catch {
      return;
    }
    const now = Date.now();
    this.shares = shares.filter((share) => share.until > now);
    clearTimeout(this.ending);
    if (this.shares.length > 0) {
      this.follow();
      // When the first one ends by itself, it is let go.
      const next = Math.min(...this.shares.map((share) => share.until));
      this.ending = setTimeout(() => void this.refresh(), Math.max(next - now, 0) + 1_000);
    } else {
      this.unfollow();
    }
    for (const listener of this.listeners) listener(this.shares);
  }

  private follow() {
    if (this.watch !== undefined || !navigator.geolocation) return;
    this.watch = navigator.geolocation.watchPosition(
      (position) => {
        this.problem = undefined;
        const { latitude, longitude, accuracy } = position.coords;
        this.latest = { latitude, longitude, accuracy };
        for (const share of this.shares) this.offer(share.room_id);
      },
      (error) => {
        this.problem = error.code === error.PERMISSION_DENIED ? "denied" : "unknown";
        for (const listener of this.listeners) listener(this.shares);
      },
      { enableHighAccuracy: true, maximumAge: 10_000 },
    );
  }

  private unfollow() {
    if (this.watch !== undefined) navigator.geolocation.clearWatch(this.watch);
    this.watch = undefined;
    for (const timer of this.held.values()) clearTimeout(timer);
    this.held.clear();
  }

  /** Sends the latest place to a room now, or once enough time has gone by since the last. */
  private offer(roomId: string) {
    const wait = AT_MOST_EVERY - (Date.now() - (this.sentAt.get(roomId) ?? 0));
    if (wait <= 0) {
      if (this.latest) void this.send(roomId, this.latest);
      return;
    }
    // Held back, not dropped: the device may not move again for a while.
    if (this.held.has(roomId)) return;
    this.held.set(
      roomId,
      setTimeout(() => {
        this.held.delete(roomId);
        if (this.latest && this.shares.some((share) => share.room_id === roomId)) void this.send(roomId, this.latest);
      }, wait),
    );
  }

  private async send(roomId: string, here: Here) {
    this.sentAt.set(roomId, Date.now());
    try {
      await this.client.shareLocationNow(roomId, here.latitude, here.longitude, here.accuracy);
    } catch {
      // Ended elsewhere (another device, or its time): the core knows.
      void this.refresh();
    }
  }

  /** Lets go of the place: when the account is signed out of, or another is chosen. */
  close() {
    clearTimeout(this.ending);
    this.unfollow();
    this.listeners.clear();
  }
}

const sharings = new WeakMap<Client, LocationSharing>();

/** The shares of `client`'s account, made once; it starts following what is shared already. */
export function locationSharing(client: Client): LocationSharing {
  let sharing = sharings.get(client);
  if (!sharing) {
    sharing = new LocationSharing(client);
    sharings.set(client, sharing);
    void sharing.refresh();
  }
  return sharing;
}

/** The rooms the place is shared in now, kept up to date. */
export function useLocationShares(client: Client): LocationShare[] {
  const sharing = locationSharing(client);
  const [shares, setShares] = useState(sharing.current);
  useEffect(() => {
    setShares(sharing.current);
    return sharing.subscribe(setShares);
  }, [sharing]);
  return shares;
}
