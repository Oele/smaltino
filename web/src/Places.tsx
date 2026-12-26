import { t } from "./i18n";
import { useContext, useEffect, useState } from "react";
import type { Client, EventBody, Timeline } from "./core";
import { clockTime } from "./format";
import { SHARE_FOR, locationSharing, useLocationShares } from "./liveLocation";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Icon, IconButton } from "./Icon";
import { KnownRooms } from "./known-rooms";
import { RoomContext } from "./LinkCard";
import { MapView, type View } from "./Map";
import { PLACE_ZOOM, SEALED_CHANGED, degrees, mapSource, placeLink, sealedMaps } from "./map";
import { Unfold } from "./Unfold";
import { Banner } from "./Banner";
import { ErrorText } from "./ErrorText";
import { LoadingInline } from "./Loading";
import { TextInput } from "./TextInput";
import { Segmented } from "./Choices";
import { inOrder } from "./sendOrder";

type Location = Extract<EventBody, { type: "location" }>;
type LiveLocation = Extract<EventBody, { type: "live_location" }>;

/** What a place sent in a message is called: in the sender's words, else what it is. */
export function placeTitle(body: Location): string {
  return body.description ?? (body.sender_was_there ? t("Location") : t("Place"));
}

/** Whether places from encrypted rooms are drawn on a map, as the settings say, kept up to date. */
function useSealedMaps(): boolean {
  const [on, setOn] = useState(sealedMaps);
  useEffect(() => {
    const changed = () => setOn(sealedMaps());
    window.addEventListener(SEALED_CHANGED, changed);
    return () => window.removeEventListener(SEALED_CHANGED, changed);
  }, []);
  return on;
}

/**
 * A place sent in a message: on a map, unless the room is encrypted and the user has not
 * said that OpenStreetMap may see such places; under it what it is called, where it is in
 * degrees, and the way to open it on openstreetmap.org.
 */
export function PlaceCard({ body }: { body: Location }) {
  const roomId = useContext(RoomContext);
  // Not known to be open: then as an encrypted one.
  const sealed = useContext(KnownRooms).find((room) => room.id === roomId)?.is_encrypted ?? true;
  const sealedToo = useSealedMaps();
  const place = body.place;
  if (!place) return null;
  const title = placeTitle(body);
  const drawn = !sealed || sealedToo;
  return (
    <figure className="place-card">
      {drawn ? (
        <MapView
          className="place-map"
          view={{ latitude: place.latitude, longitude: place.longitude, zoom: PLACE_ZOOM }}
          label={t("Map of {place}", { place: title })}
        />
      ) : (
        <div className="place-plain" title={t("Not shown on a map: OpenStreetMap would learn where it is. Maps in encrypted rooms can be switched on in the settings.")}>
          <Icon name="place" />
        </div>
      )}
      <figcaption>
        <span className="place-title">{title}</span>
        <span className="muted small">
          {degrees(place.latitude, place.longitude)}
          {place.uncertainty ? ` (± ${Math.round(place.uncertainty)} m)` : ""}
        </span>
        <a href={placeLink(place.latitude, place.longitude)} target="_blank" rel="noopener noreferrer">
          {t("Open in map")}
        </a>
      </figcaption>
    </figure>
  );
}

/** Whether a share of a place as it changes is going on, as time passes: it ends by itself. */
function useStillLive(body: LiveLocation): boolean {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!body.live || body.until <= now) return;
    // (A day at most: a browser's timer of more than 24 days goes off at once, and how long
    // somebody shares is for them to say.)
    const timer = setTimeout(() => setNow(Date.now()), Math.min(body.until - now + 500, 86_400_000));
    return () => clearTimeout(timer);
  }, [body.live, body.until, now]);
  return body.live && body.until > now;
}

/**
 * Someone's place as it changes (live location): the latest on a map (as a place is, and
 * as a place is not where the room is encrypted unless the user said so), whether it is still
 * shared and until when, and when it came; for the user's own share going on, the way to
 * stop it.
 */
export function LiveLocationCard({ body, client, own }: { body: LiveLocation; client: Client; own: boolean }) {
  const roomId = useContext(RoomContext);
  const sealed = useContext(KnownRooms).find((room) => room.id === roomId)?.is_encrypted ?? true;
  const sealedToo = useSealedMaps();
  const live = useStillLive(body);
  const [busy, setBusy] = useState(false);
  const place = body.place;
  const title = body.description ?? t("Live location");
  const drawn = !sealed || sealedToo;
  return (
    <figure className={live ? "place-card live-location" : "place-card live-location over"}>
      {place && drawn ? (
        <MapView
          className="place-map"
          view={{ latitude: place.latitude, longitude: place.longitude, zoom: PLACE_ZOOM }}
          label={t("Map of {place}", { place: title })}
        />
      ) : (
        <div className="place-plain">
          <Icon name="place" />
        </div>
      )}
      <figcaption>
        <span className="place-title">{title}</span>
        <span className="muted small" role="status">
          {live ? t("Shared until {time}", { time: clockTime(body.until) }) : t("No longer shared")}
          {body.updated !== null ? ` · ${t("Updated {time}", { time: clockTime(body.updated) })}` : ` · ${t("Waiting for a place…")}`}
        </span>
        {place && (
          <span className="muted small">
            {degrees(place.latitude, place.longitude)}
            {place.uncertainty ? ` (± ${Math.round(place.uncertainty)} m)` : ""}
          </span>
        )}
        {place && (
          <a href={placeLink(place.latitude, place.longitude)} target="_blank" rel="noopener noreferrer">
            {t("Open in map")}
          </a>
        )}
        {own && live && (
          <button
            type="button"
            className="link"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              if (roomId) void locationSharing(client).stop(roomId).finally(() => setBusy(false));
            }}
          >
            {t("Stop sharing")}
          </button>
        )}
      </figcaption>
    </figure>
  );
}

/** Over a room the user shares their place in: that it is, until when, and the way to stop. */
export function SharingHere({ client, roomId }: { client: Client; roomId: string }) {
  const share = useLocationShares(client).find((one) => one.room_id === roomId);
  const [busy, setBusy] = useState(false);
  return (
    <Unfold>
      {share && (
        <Banner
          tone="info"
          text={t("You share your location here until {time}.", { time: clockTime(share.until) })}
          icon="place"
          className="live-sharing"
          actions={[
            {
              label: t("Stop sharing"),
              main: true,
              disabled: busy,
              onClick: () => {
                setBusy(true);
                void locationSharing(client).stop(roomId).finally(() => setBusy(false));
              },
            },
          ]}
        />
      )}
    </Unfold>
  );
}

/** Where the device is, as the browser says, and how far off that may be. */
type Here = { latitude: number; longitude: number; accuracy: number };

/** Where a map starts before the device's place is known: most of the world. */
const WORLD: View = { latitude: 30, longitude: 10, zoom: 2 };

/**
 * Sending a place: a map with a pin at its middle, opened where the device is once the
 * browser says (it asks the user first). "Send my location" sends where the device is;
 * moving the map puts the pin elsewhere, and "Send this place" sends that. Words to go
 * with it may be added.
 */
export function LocationDialog({
  client,
  roomId,
  timeline,
  replyTo,
  onSent,
  onDone,
}: {
  client: Client;
  roomId: string;
  timeline: Timeline;
  replyTo?: string;
  /** Called when a place was sent, or sharing one began: the conversation goes to its latest message. */
  onSent: () => void;
  onDone: () => void;
}) {
  const [view, setView] = useState<View>(WORLD);
  const [lasting, setLasting] = useState<number>(SHARE_FOR[0]);
  const [here, setHere] = useState<Here>();
  const [finding, setFinding] = useState(false);
  const [unknown, setUnknown] = useState<string>();
  const [words, setWords] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const [fix, setFix] = useState<string>();
  useEffect(() => {
    void mapSource().then((source) => setFix(source.fix));
  }, []);

  const find = () => {
    if (!navigator.geolocation) {
      setUnknown(t("This browser cannot say where you are: move the map to the place."));
      return;
    }
    setFinding(true);
    setUnknown(undefined);
    navigator.geolocation.getCurrentPosition(
      (position) => {
        const found = { latitude: position.coords.latitude, longitude: position.coords.longitude, accuracy: position.coords.accuracy };
        setHere(found);
        setView({ latitude: found.latitude, longitude: found.longitude, zoom: PLACE_ZOOM });
        setFinding(false);
      },
      (error) => {
        setFinding(false);
        setUnknown(
          error.code === error.PERMISSION_DENIED
            ? t("Where you are is not known: the browser was not allowed to say. Move the map to the place, or allow it in the browser.")
            : t("Where you are could not be found: move the map to the place."),
        );
      },
      { enableHighAccuracy: true, timeout: 20_000, maximumAge: 60_000 },
    );
  };
  // Asked at once: the user chose to send a place.
  useEffect(find, []);

  const sent = () => {
    onSent();
    onDone();
  };
  const send = (latitude: number, longitude: number, accuracy: number | undefined, whereIAm: boolean) => {
    setBusy(true);
    setProblem(undefined);
    inOrder(roomId, () => timeline.sendLocation(latitude, longitude, accuracy, words.trim() || undefined, whereIAm, replyTo)).then(sent, (e) => {
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    });
  };

  return (
    <Dialog title={t("Location")} onClose={onDone}>
      <div className="stack location-form">
        <div className="location-map">
          <MapView view={view} onView={setView} label={t("Map: the pin in its middle is the place that is sent")} />
          {here && (
            <IconButton
              icon="locate"
              className="map-locate"
              label={t("Back to where you are")}
              onClick={() => setView({ latitude: here.latitude, longitude: here.longitude, zoom: Math.max(view.zoom, PLACE_ZOOM) })}
            />
          )}
        </div>
        <p className="muted small">
          {t("The map comes from OpenStreetMap, which sees the part of it you look at.")}{" "}
          {fix && (
            <a href={fix} target="_blank" rel="noopener noreferrer">
              {t("Report a mistake in the map")}
            </a>
          )}
        </p>
        {finding && <LoadingInline words={t("Finding where you are…")} />}
        {unknown && <p className="muted" role="status">{unknown}</p>}
        <TextInput label={t("What it is (optional)")} value={words} onChange={setWords} limit={200} />
        {problem && <ErrorText text={problem} assertive />}
        {/* Or where the device is as it changes, for a while: followed while this page is open. */}
        {!replyTo && <fieldset className="live-share">
          <legend>{t("Share my location as it changes")}</legend>
          <p className="muted small">{t("Everyone in the room sees where you are until the time is up or you stop it, for as long as this page stays open.")}</p>
          <span className="live-share-row">
            {/* One of three short ones, seen at once: segmented, as on Android and iOS. */}
            <Segmented
              label={t("For how long")}
              value={lasting}
              options={SHARE_FOR.map((minutes) => [minutes, minutes < 60 ? t("{n} minutes", { n: minutes }) : minutes === 60 ? t("1 hour") : t("{n} hours", { n: minutes / 60 })] as const)}
              onChange={setLasting}
            />
            {/* Beside the main thing (sending a place): outlined, as on Android and iOS. */}
            <Button
              kind="outlined"
              disabled={busy || !here}
              onClick={() => {
                setBusy(true);
                setProblem(undefined);
                locationSharing(client)
                  .start(roomId, lasting, here)
                  .then(sent, (e) => {
                    setProblem(e instanceof Error ? e.message : String(e));
                    setBusy(false);
                  });
              }}
            >
              {t("Share live location")}
            </Button>
          </span>
        </fieldset>}
        {/* As Android's page: no Cancel (the cross closes it); sending where the device is is the
            main thing, filled, the place under the pin beside it, outlined; at the end. */}
        <span className="dialog-actions">
          <Button kind="outlined" disabled={busy} onClick={() => send(view.latitude, view.longitude, undefined, false)}>
            {t("Send this place")}
          </Button>
          <Button kind="filled" disabled={busy || !here} onClick={() => here && send(here.latitude, here.longitude, here.accuracy, true)}>
            {t("Send my location")}
          </Button>
        </span>
      </div>
    </Dialog>
  );
}
