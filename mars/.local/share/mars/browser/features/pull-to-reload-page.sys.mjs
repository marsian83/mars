// The page's part of pull to reload (pull-to-reload.sys.mjs): what counts as a pull.
//
// The browser stretches a page that is pulled past its top. How far is worked out here the way it
// does it (Axis::OverscrollBy in gfx/layers/apz/src/Axis.cpp; it tells nobody), so the arrow
// moves with the page as one thing. Once the page is stretched far enough it reloads, the fingers
// still down: nothing says at once when they are lifted off a touchpad. When they stop, they may
// be resting or gone, so the arrow fades where it is: it is back where it was with the next
// movement, and the pull is over once the page has sprung back (scrollend, about 0.6 s after the
// fingers left and never while they rest).
//
// So that nobody reloads by accident:
//  - the page is at its top when the fingers start. Scrolling up to the top and on is no pull,
//    and neither are the flicks that follow one another on the way there
//  - it takes a long pull, straight down, that ends in a stroke longer than a flick lasts: flicks
//    that follow one another don't add up to a pull. Going back undoes it
//  - a page that handles its own scrolling keeps it: one that takes the event, says so with
//    overscroll-behavior or touch-action (a drawing, a map), or has something scrolled of its own
//    under the fingers
//
// Fingers on a touchpad: the browser scrolls by pixels for them and by lines for a mouse wheel,
// which never pulls. It makes up the glide after a flick itself, so each of these events is
// fingers moving.

const NEW_MOVE_AFTER_MS = 120;
// flicks on the way to the top follow one another faster than this
const FLICKS_APART_MS = 350;
const LEAST_MS = 250;
// longer than fingers rest on the way
const NEW_START_MS = 1500;
// how far the page is stretched when it reloads
const WHOLE_PX = 26;
// how far a pull that is still too short in time gets
const NOT_YET = 0.95;
// the browser's own: a sixteenth of the movement, less the further it is, at most 8 px at once
const RESISTANCE = 16;
const MOST_AT_ONCE = 8;
// the fingers have stopped
const STILL_MS = 150;
// and nothing more came: a page that wasn't stretched has nothing to spring back from
const GIVE_UP_MS = 5000;
// a finger on a screen moves a page 1:1, fingers on a touchpad several times as far
const TOUCH_GAIN = 3;
const STRAIGHT = 2.5;
const LEAST_ACROSS_PX = 120;
// the values of touch-action that leave dragging down to the browser
const DRAGS_DOWN = /auto|manipulation|pan-y|pan-down/;
const SEARCH = "[type=search], [role=searchbox], [role=combobox], [role=search] *, search *";

export class MarsPullToReloadChild extends JSWindowActorChild {
  #pull = null;
  // the last scrolling that was no pull
  #scrolledAt = -Infinity;
  #movedAt = -Infinity;
  #touchedAt = null;
  #still = 0;
  // the movement under way has reloaded the page already
  #isSpent = false;
  #typedIn = new Set();

  handleEvent(event) {
    if (event.type === "input") {
      this.#typed(event);
      return;
    }
    if (this.browsingContext !== this.browsingContext.top) {
      return;
    }
    switch (event.type) {
      case "wheel":
        this.#wheeled(event);
        break;
      case "scroll":
        if (event.target === this.document) {
          this.#scrolledAt = event.timeStamp;
        }
        break;
      case "scrollend":
        if (event.target === this.document && this.#touchedAt === null) {
          this.#isSpent = false;
          this.#cancel();
        }
        break;
      case "touchstart":
        this.#touched(event);
        break;
      case "touchmove":
        this.#dragged(event);
        break;
      case "pagehide":
        // it may be kept to go back to, and its arrow must not stay for the next page
        this.#end();
        this.sendAsyncMessage("LetGo");
        break;
      default:
        this.#touchedAt = null;
        this.#cancel();
    }
  }

  receiveMessage({ name }) {
    if (name === "HasText") {
      return this.#hasText();
    }
    // Spent: these fingers have reloaded the page, here or before this one came, and may rest
    // and go on. It counts until they are lifted
    this.#isSpent = true;
    this.#cancel();
    return undefined;
  }

  didDestroy() {
    this.contentWindow?.clearTimeout(this.#still);
  }

  #wheeled(event) {
    const { timeStamp: now } = event;
    const isNew = now - this.#movedAt > NEW_MOVE_AFTER_MS;
    this.#isSpent &&= now - this.#movedAt < NEW_START_MS;
    this.#movedAt = now;
    if (event.deltaMode !== event.DOM_DELTA_PIXEL || event.defaultPrevented) {
      this.#cancel();
      return;
    }
    if (!this.#pull && !this.#isSpent && isNew && event.deltaY < 0 && this.#mayPull(event)) {
      this.#begin(now);
    }
    if (!this.#pull) {
      this.#scrolledAt = now;
      return;
    }
    if (isNew) {
      this.#pull.from = now;
    }
    this.#moved(now, -event.deltaY, event.deltaX);
    if (this.#pull) {
      const { contentWindow: page } = this;
      page.clearTimeout(this.#still);
      this.#still = page.setTimeout(() => {
        this.sendAsyncMessage("Still");
        this.#still = page.setTimeout(() => this.#cancel(), GIVE_UP_MS);
      }, STILL_MS);
    }
  }

  #touched(event) {
    this.#cancel();
    this.#touchedAt = null;
    if (event.touches.length === 1 && this.#mayPull(event) && !this.#isDrawnOn(event)) {
      const [{ screenX: x, screenY: y }] = event.touches;
      this.#touchedAt = { x, y };
      this.#begin(event.timeStamp);
    }
  }

  #dragged(event) {
    if (!this.#pull || this.#touchedAt === null) {
      return;
    }
    if (event.touches.length !== 1 || event.defaultPrevented) {
      this.#cancel();
      return;
    }
    const [{ screenX: x, screenY: y }] = event.touches;
    this.#moved(
      event.timeStamp,
      (y - this.#touchedAt.y) * TOUCH_GAIN,
      (x - this.#touchedAt.x) * TOUCH_GAIN
    );
    this.#touchedAt = { x, y };
  }

  #begin(now) {
    this.#pull = { from: now, down: 0, across: 0, stretched: 0 };
  }

  #moved(now, down, across) {
    const pull = this.#pull;
    const { devicePixelRatio: scale, innerHeight } = this.contentWindow;
    pull.down += down;
    pull.across += across;
    // in the pixels of the screen, as the browser counts
    pull.stretched +=
      down < 0
        ? down * scale
        : Math.min(
            (down * scale * (1 - pull.stretched / (innerHeight * scale))) / RESISTANCE,
            MOST_AT_ONCE
          );
    const isAskew = Math.abs(pull.across) > Math.max(LEAST_ACROSS_PX, pull.down / STRAIGHT);
    if (pull.stretched <= 0 || isAskew) {
      this.#cancel();
      return;
    }
    const share = pull.stretched / scale / WHOLE_PX;
    if (share >= 1 && now - pull.from >= LEAST_MS) {
      this.#end();
      this.sendAsyncMessage("Reload");
      return;
    }
    this.sendAsyncMessage("Pulled", Math.min(share, NOT_YET));
  }

  #cancel() {
    if (this.#pull) {
      this.#end();
      this.sendAsyncMessage("LetGo");
    }
  }

  #end() {
    this.#pull = null;
    this.contentWindow?.clearTimeout(this.#still);
  }

  #mayPull(event) {
    const { contentWindow: page, document } = this;
    if (
      page.scrollY > 0 ||
      event.timeStamp - this.#scrolledAt < FLICKS_APART_MS ||
      event.defaultPrevented ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey ||
      event.metaKey ||
      page.visualViewport.scale > 1 ||
      document.fullscreenElement
    ) {
      return false;
    }
    const { documentElement: root, body } = document;
    // only the root's overscroll-behavior is the page's own. Either may be held still, as under
    // a dialog
    const isHeld =
      page.getComputedStyle(root).overscrollBehaviorY !== "auto" ||
      [root, body].some(part => part && page.getComputedStyle(part).overflowY === "hidden");
    return !isHeld && !this.#keepsScroll(event.composedTarget, [root, body]);
  }

  // Something under the fingers, a list or a text box, is itself scrolled down, or keeps its
  // scrolling from the page
  #keepsScroll(target, wholePage) {
    return this.#someAbove(
      target,
      (node, style) =>
        !wholePage.includes(node) &&
        node.scrollHeight > node.clientHeight + 1 &&
        /auto|scroll/.test(style.overflowY) &&
        (node.scrollTop > 0 || style.overscrollBehaviorY !== "auto")
    );
  }

  #isDrawnOn({ composedTarget }) {
    return this.#someAbove(composedTarget, (_node, style) => !DRAGS_DOWN.test(style.touchAction));
  }

  #someAbove(target, isIt) {
    for (let node = target; node; node = node.flattenedTreeParentNode) {
      if (
        node.nodeType === node.ELEMENT_NODE &&
        isIt(node, this.contentWindow.getComputedStyle(node))
      ) {
        return true;
      }
    }
    return false;
  }

  // What someone typed, wherever on the page it is, and not what the site filled in. A search
  // is no loss.
  #typed({ isTrusted, composedTarget: field }) {
    if (!isTrusted || field.matches?.(SEARCH)) {
      return;
    }
    for (const earlier of this.#typedIn) {
      if (!earlier.isConnected) {
        this.#typedIn.delete(earlier);
      }
    }
    if (!this.#typedIn.size) {
      // a frame is only asked about its text once it has been heard of
      this.sendAsyncMessage("Typed");
    }
    this.#typedIn.add(field);
  }

  #hasText() {
    return [...this.#typedIn].some(field => {
      const isPage = field.isContentEditable || field.ownerDocument.designMode === "on";
      const text = isPage ? field.textContent : field.value;
      return field.isConnected && Boolean(text?.trim());
    });
  }
}
