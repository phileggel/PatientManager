import { useLayoutEffect, useRef } from "react";
import { messageRooms } from "./openDialogs";

interface MessageRoomProps {
  /** The space around the message; none of it shows without one. */
  className?: string;
}

/**
 * The place a window keeps for a message, above its buttons, so that it covers none
 * (#1273). Every window has one at its foot (`NativeDialog`); one with buttons puts this
 * before them.
 */
export function MessageRoom({ className = "px-5 py-3" }: MessageRoomProps) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const room = ref.current;
    if (!room) return;
    messageRooms.add(room);
    return () => messageRooms.remove(room);
  }, []);
  return <div ref={ref} className={`flex shrink-0 flex-col gap-3 empty:hidden ${className}`} />;
}
