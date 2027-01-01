// Pop-ups float in the middle of the screen at the size they ask for: a password manager's window, a
// site's sign-in. They go by how they were opened, not by who did: one that a page or an add-on
// opens as a pop-up has no toolbar, and the browser says so before anything of it is drawn.
//
// A window on Wayland can't ask to float, and GTK opens one at the size it had before the page's
// was set. So Hyprland sees to both (hypr/pop-ups.lua), by the title the window opens with:
// "Pop-up", then its size. The page's own title waits until Hyprland says that the window is there:
// on a busy computer the browser is done with it before GTK sends it off.

import { hearHyprland, isOnHyprland } from "resource://mars/hyprland.sys.mjs";

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

const TITLE = "Pop-up";
const SHOWN = "xul-window-visible";
const DRAWN = "browser-delayed-startup-finished";
// a page gets its title back by then, whatever became of its window
const LONGEST_MS = 10_000;

// the pop-ups whose own title waits: {title, isDrawn, isThere}
const waiting = new Map();
let hyprland = null;

// A website's own app (web-apps.sys.mjs) is one window with a launcher, toolbar or not.
function isPopUp({ document: { documentElement: root } }) {
  return root.getAttribute("windowtype") === "navigator:browser" && !root.hasAttribute("taskbartab");
}

function nameIfPopUp(window) {
  if (isPopUp(window)) {
    window.document.title = TITLE;
    waiting.set(window, { title: TITLE, isDrawn: false, isThere: false });
    hyprland ??= hearHyprland({ heard, closed });
  }
}

function tellSize(window, frame) {
  const { gBrowser } = window;
  const width = {};
  const height = {};
  frame.getSize(width, height);
  const scale = frame.devicePixelsPerDesktopPixel;
  gBrowser.updateTitlebar = () => {};
  frame.title = `${TITLE} ${Math.round(width.value / scale)}x${Math.round(height.value / scale)}`;
  waiting.get(window).title = frame.title;
}

function heard(line) {
  if (!line.startsWith("openwindow>>")) {
    return;
  }
  for (const popUp of waiting.values()) {
    if (!popUp.isThere && line.endsWith(`,${popUp.title}`)) {
      popUp.isThere = true;
      break;
    }
  }
  giveTitlesBack();
}

function closed() {
  hyprland = null;
  for (const popUp of waiting.values()) {
    popUp.isThere = true;
  }
  giveTitlesBack();
}

// Which of two with one title is there can't be told, so they wait for each other.
function isReady({ title, isDrawn }) {
  return isDrawn && [...waiting.values()].every(other => other.title !== title || other.isThere);
}

function giveTitlesBack() {
  const ready = [...waiting].filter(([, popUp]) => isReady(popUp));
  for (const [window] of ready) {
    giveTitleBack(window);
  }
  if (!waiting.size) {
    hyprland?.close();
  }
}

function giveTitleBack(window) {
  const { gBrowser } = window;
  waiting.delete(window);
  if (Object.hasOwn(gBrowser ?? {}, "updateTitlebar")) {
    delete gBrowser.updateTitlebar;
    gBrowser.updateTitlebar();
  }
}

function drawn(window) {
  const popUp = waiting.get(window);
  if (popUp) {
    popUp.isDrawn = true;
    giveTitlesBack();
    setTimeout(() => {
      popUp.isThere = true;
      giveTitlesBack();
    }, LONGEST_MS);
  }
}

const watcher = {
  observe(subject, topic) {
    if (topic === "domwindowopened") {
      if (!subject.toolbar.visible) {
        subject.addEventListener("DOMContentLoaded", () => nameIfPopUp(subject), { once: true });
      }
    } else if (topic === "domwindowclosed") {
      if (waiting.delete(subject)) {
        giveTitlesBack();
      }
    } else if (topic === SHOWN) {
      const shown = subject.QueryInterface(Ci.nsIInterfaceRequestor);
      const window = shown.getInterface(Ci.nsIDOMWindow);
      if (waiting.has(window)) {
        tellSize(window, shown.getInterface(Ci.nsIBaseWindow));
      }
    } else {
      drawn(subject);
    }
  },
};

export function start(undo) {
  if (!isOnHyprland) {
    return;
  }
  Services.ww.registerNotification(watcher);
  undo(() => Services.ww.unregisterNotification(watcher));
  for (const topic of [SHOWN, DRAWN]) {
    Services.obs.addObserver(watcher, topic);
    undo(() => Services.obs.removeObserver(watcher, topic));
  }
  undo(() => {
    [...waiting.keys()].forEach(giveTitleBack);
    hyprland?.close();
  });
}
