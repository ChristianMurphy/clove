import { useSyncExternalStore } from "react";

// Whether the window is shown and in front. Polls that cost the machine
// something (process scans) pause otherwise.
const active = () => document.visibilityState === "visible" && document.hasFocus();

function subscribe(cb: () => void) {
  window.addEventListener("focus", cb);
  window.addEventListener("blur", cb);
  document.addEventListener("visibilitychange", cb);
  return () => {
    window.removeEventListener("focus", cb);
    window.removeEventListener("blur", cb);
    document.removeEventListener("visibilitychange", cb);
  };
}

export function useWindowActive(): boolean {
  return useSyncExternalStore(subscribe, active);
}
