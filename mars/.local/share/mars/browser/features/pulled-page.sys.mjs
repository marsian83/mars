// A page being pulled down to reload it (pull-to-reload.sys.mjs): the page follows the fingers, a
// little less the further it goes, and an arrow stands in the gap over it. Let go far enough, the
// page stays open a little, with the arrow turning, until the new one is there.
//
// It belongs to the tab and not to the page's actor, as it outlives the page it reloads.

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

const SVG = "http://www.w3.org/2000/svg";
const ARROW = "M13 8a5 5 0 1 1-1.6-3.7L13 5.8M13 2.6v3.2H9.8";
// the page moves a little over half as far as the fingers at first, and never this far
const FOLLOWS = 0.55;
const FARTHEST_PX = 420;
const WHOLE_PX = 96;
const HELD_PX = 64;
const SETTLE = { duration: 380, easing: "cubic-bezier(0.22, 1, 0.36, 1)" };
const STILL = { duration: 120, easing: "ease-out" };
// less than this and nobody saw that it reloaded
const LEAST_TURN_MS = 650;
// a page that is slow, or isn't reloading after all: the site or the browser may ask first, and
// be told no
const MOST_TURN_MS = 8000;

const FOLLOWING = "following";
// let go, and it isn't settled yet whether it reloads, or it does
const BUSY = "busy";
const CLOSING = "closing";
const GONE = "gone";

const pulled = new WeakMap();

export class PulledPage {
  #browser;
  #stack;
  #gap;
  #state = FOLLOWING;
  #offset = 0;
  // where the fingers began, when they caught the page on its way back
  #caughtAt = 0;
  #moves = [];
  // the browser itself holds a listener only weakly
  #listening = null;
  #gone = new AbortController();

  static of(browser) {
    return pulled.get(browser) ?? null;
  }

  // For fingers that begin to pull: a page on its way back is caught where it is. None while one
  // reloads.
  static begin(browser) {
    const page = PulledPage.of(browser);
    if (!page) {
      return new PulledPage(browser);
    }
    if (page.#state === BUSY) {
      return null;
    }
    page.#catch();
    return page;
  }

  constructor(browser) {
    this.#browser = browser;
    this.#stack = browser.closest(".browserStack");
    const { ownerDocument: document } = browser;
    this.#gap = document.createElement("div");
    this.#gap.className = "mars-pull-gap";
    const drawing = document.createElementNS(SVG, "svg");
    drawing.setAttribute("viewBox", "0 0 16 16");
    const arrow = document.createElementNS(SVG, "path");
    arrow.setAttribute("d", ARROW);
    drawing.append(arrow);
    this.#gap.append(drawing);
    this.#stack.prepend(this.#gap);
    this.#stack.toggleAttribute("mars-pulled", true);
    pulled.set(browser, this);
    // Zen moves a page to the window that is looked at, and leaves this browser behind
    const { signal } = this.#gone;
    browser.addEventListener("SwapDocShells", () => this.remove(), { signal });
  }

  // distance: how far the fingers have gone, in the page's pixels
  pull(distance) {
    if (this.#state !== FOLLOWING) {
      return;
    }
    const stretch = ((this.#caughtAt + distance) * FOLLOWS) / FARTHEST_PX;
    this.#moveTo(FARTHEST_PX * (1 - 1 / (stretch + 1)));
    this.#gap.toggleAttribute("far-enough", this.isFarEnough);
  }

  get isFarEnough() {
    return this.#offset >= WHOLE_PX;
  }

  letGo() {
    if (this.#state === FOLLOWING) {
      this.#state = BUSY;
    }
  }

  // Reloads the page and closes once the new one is in its place.
  async reload() {
    if (this.#state !== BUSY) {
      return;
    }
    this.#gap.toggleAttribute("turning", true);
    const since = ChromeUtils.now();
    const arrived = this.#arrival();
    this.#browser.reload();
    this.#settleAt(HELD_PX);
    await Promise.race([arrived, after(MOST_TURN_MS)]);
    this.#stopListening();
    await after(LEAST_TURN_MS - (ChromeUtils.now() - since));
    await this.close();
  }

  async close() {
    if (this.#state === GONE) {
      return;
    }
    this.#state = CLOSING;
    await this.#settleAt(0);
    if (this.#state === CLOSING) {
      this.remove();
    }
  }

  // Puts everything back at once. Another page may be pulled in this tab by now.
  remove() {
    this.#state = GONE;
    this.#gone.abort();
    this.#stopListening();
    this.#stopMoving();
    this.#gap.remove();
    if (PulledPage.of(this.#browser) === this) {
      pulled.delete(this.#browser);
      this.#browser.style.removeProperty("translate");
      this.#stack.toggleAttribute("mars-pulled", false);
    }
  }

  #catch() {
    const shown =
      this.#browser.getBoundingClientRect().y - this.#stack.getBoundingClientRect().y;
    this.#state = FOLLOWING;
    this.#stopMoving();
    this.#gap.toggleAttribute("turning", false);
    const offset = Math.min(Math.max(shown, 0), FARTHEST_PX - 1);
    this.#caughtAt = (FARTHEST_PX / FOLLOWS) * (1 / (1 - offset / FARTHEST_PX) - 1);
    this.#moveTo(offset);
  }

  #moveTo(offset) {
    this.#offset = offset;
    this.#browser.style.translate = `0 ${offset}px`;
    for (const [name, value] of Object.entries(gapAt(offset))) {
      this.#gap.style.setProperty(name, value);
    }
  }

  #stopMoving() {
    for (const move of this.#moves) {
      move.cancel();
    }
    this.#moves = [];
  }

  #settleAt(offset) {
    const { defaultView: window } = this.#browser.ownerDocument;
    const from = this.#offset;
    this.#stopMoving();
    this.#moveTo(offset);
    const isStill = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const timing = isStill ? STILL : SETTLE;
    this.#moves = [
      this.#browser.animate({ translate: [`0 ${from}px`, `0 ${offset}px`] }, timing),
      this.#gap.animate([gapAt(from), gapAt(offset)], timing),
    ];
    return Promise.allSettled(this.#moves.map(move => move.finished));
  }

  // Settled once another document is there, or the load has stopped without one. What an earlier
  // load still says, or a page that only changes its own address, is neither.
  #arrival() {
    const { promise, resolve } = Promise.withResolvers();
    const { LOCATION_CHANGE_SAME_DOCUMENT, STATE_IS_NETWORK, STATE_START, STATE_STOP } =
      Ci.nsIWebProgressListener;
    let hasStarted = false;
    const listener = {
      QueryInterface: ChromeUtils.generateQI([
        "nsIWebProgressListener",
        "nsISupportsWeakReference",
      ]),
      onLocationChange(progress, _request, _location, flags) {
        if (progress.isTopLevel && !(flags & LOCATION_CHANGE_SAME_DOCUMENT)) {
          resolve();
        }
      },
      onStateChange(progress, _request, flags) {
        if (!progress.isTopLevel || !(flags & STATE_IS_NETWORK)) {
          return;
        }
        if (flags & STATE_START) {
          hasStarted = true;
        } else if (flags & STATE_STOP && hasStarted) {
          resolve();
        }
      },
    };
    const { webProgress } = this.#browser;
    this.#listening = { webProgress, listener };
    webProgress.addProgressListener(
      listener,
      Ci.nsIWebProgress.NOTIFY_LOCATION | Ci.nsIWebProgress.NOTIFY_STATE_NETWORK
    );
    return promise;
  }

  #stopListening() {
    const { webProgress, listener } = this.#listening ?? {};
    this.#listening = null;
    try {
      webProgress?.removeProgressListener(listener);
    } catch {
      // the page went to another window, and took it along
    }
  }
}

function gapAt(offset) {
  return { "--offset": `${offset}px`, "--share": Math.min(offset / WHOLE_PX, 1) };
}

function after(ms) {
  return new Promise(resolve => setTimeout(resolve, Math.max(0, ms)));
}
