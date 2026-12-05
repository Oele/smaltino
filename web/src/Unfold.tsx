import { type ReactNode, useEffect, useRef, useState } from "react";
import { duration, lessMotion } from "./motion";

/**
 * A bar that comes and goes in the flow of the page, over the list or over a conversation
 * (the connection, catching up, a call, people asking to join, a place shared, a changed
 * identity): it opens out and fades in as it comes, and closes and fades as it goes, at the
 * motion token `medium` (the design system's banners and bars), rather than pushing what is
 * under it away in one frame. What it shows is `children`; nothing (null, undefined, false)
 * is that it goes, showing what it showed last while it goes. Where the system asks for less
 * motion it comes and goes at once.
 */
export function Unfold({ children }: { children: ReactNode }) {
  const open = children !== null && children !== undefined && children !== false;
  const kept = useRef<ReactNode>(null);
  if (open) kept.current = children;
  // Whether it is on the page at all: from when it comes until it has gone.
  const [there, setThere] = useState(open);
  const going = !open && there;
  // Clipped while it opens or closes, not while it stands: a button's focus ring at its edge
  // is not cut off.
  const [moving, setMoving] = useState(open);
  if ((open && !there) || (going && !moving)) {
    setThere(open || there);
    setMoving(true);
  }
  useEffect(() => {
    if (!going) return;
    const gone = setTimeout(() => setThere(false), duration("medium"));
    return () => clearTimeout(gone);
  }, [going]);
  if (!open && (!there || lessMotion())) return null;
  return (
    <div
      className={["unfold", going && "going", moving && !lessMotion() && "moving"].filter(Boolean).join(" ")}
      aria-hidden={going || undefined}
      inert={going || undefined}
      onTransitionEnd={(e) => {
        if (open && e.target === e.currentTarget && e.propertyName === "grid-template-rows") setMoving(false);
      }}
    >
      <div>{open ? children : kept.current}</div>
    </div>
  );
}
