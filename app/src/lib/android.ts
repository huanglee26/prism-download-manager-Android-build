// The Android app shows every desktop window as a screen in its one web view.
//
// Rust sends `android-navigate` with a window's route (`/capture/<id>`, `/addurl`, …) where the
// desktop opens a window. From the main list the screen opens at once; on top of another screen
// it waits until that one closes (Add URL closes itself right after asking for the Download File
// screen). Closing a screen goes back to the list, or to the next waiting screen.

import { onAndroid } from "./api";

const waiting: string[] = [];

const onMain = () => location.hash.replace(/^#\/?/, "") === "";

export function androidNavigate(route: string) {
  if (!route || route === "/") {
    waiting.length = 0;
    closeDrawer();
    if (!onMain()) location.replace("#/");
    return;
  }
  const hash = `#${route.startsWith("/") ? route : `/${route}`}`;
  if (location.hash === hash || waiting.includes(hash)) return;
  if (onMain()) {
    closeDrawer();
    location.hash = hash;
  } else {
    waiting.push(hash);
  }
}

/** Closes the current screen (`win.close()` on desktop). The main list stays. */
export function androidClose() {
  if (!onMain()) location.replace("#/");
}

export const toggleDrawer = () => document.documentElement.toggleAttribute("data-drawer");
export const closeDrawer = () => document.documentElement.removeAttribute("data-drawer");

export function initAndroid() {
  if (!onAndroid) return;
  document.documentElement.dataset.platform = "android";
  void import("@tauri-apps/api/event").then(({ listen }) => listen<string>("android-navigate", (e) => androidNavigate(e.payload)));
  // Back on the list (Close, or the phone's Back button): show the next waiting screen.
  window.addEventListener("hashchange", () => {
    const next = onMain() && waiting.shift();
    if (next) location.hash = next;
  });
  // Picking something in the drawer closes it.
  document.addEventListener("click", (e) => {
    if ((e.target as Element | null)?.closest?.(".sidebar .side-item")) closeDrawer();
  });
}
