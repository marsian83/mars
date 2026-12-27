// Every browser window, the open ones and those opened later, for a feature that adds something
// to each.

const OPENED = "browser-delayed-startup-finished";

// Runs added(window) for each window and gives back what undoes it all: removed(window) for each
// one still open. When added fails for the windows open now, that is undone here and then thrown.
export function inEveryWindow(added, removed) {
  const windows = new Set();
  const stop = () => {
    Services.obs.removeObserver(add, OPENED);
    for (const window of windows) {
      removed(window);
    }
    windows.clear();
  };
  const add = window => {
    if (windows.has(window) || !window.gBrowser) {
      return;
    }
    windows.add(window);
    window.addEventListener("unload", () => windows.delete(window), { once: true });
    added(window);
  };
  Services.obs.addObserver(add, OPENED);
  try {
    for (const window of Services.wm.getEnumerator("navigator:browser")) {
      if (window.gBrowserInit?.delayedStartupFinished) {
        add(window);
      }
    }
  } catch (error) {
    stop();
    throw error;
  }
  return stop;
}

// The style sheet of what features draw over a page (features/over-page.css), once per window
// however many features draw.
const styled = new WeakSet();

export function styleOverPage(window) {
  if (!styled.has(window)) {
    styled.add(window);
    window.windowUtils.loadSheetUsingURIString(
      "resource://mars/features/over-page.css",
      window.windowUtils.AUTHOR_SHEET
    );
  }
}

// For a feature that draws elements of a class over pages. Gives back what removes them all.
export function drawOverPages(className) {
  return inEveryWindow(styleOverPage, window => {
    for (const element of window.document.querySelectorAll(`.${className}`)) {
      element.remove();
    }
  });
}
