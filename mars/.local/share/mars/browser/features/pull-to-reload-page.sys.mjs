// The page's part of pull to reload (pull-to-reload.sys.mjs): what counts as a pull, and how far
// the fingers have gone.
//
// So that nobody reloads by accident:
//  - the page is at its top when the fingers start. Scrolling up to the top and on is no pull,
//    and neither are the flicks that follow one another on the way there
//  - it goes straight down, and going back undoes it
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
// movement the page hears of this late is over, or nearly
const STALE_MS = 250;
const STRAIGHT = 2.5;
const LEAST_ACROSS_PX = 120;
// going back up while pulled closes the page, and must not scroll it as well. Where the root
// leaves its overflow alone, body's is the page's, and taking it over at the root would make a
// scroller of body
const HOLD_ROOT = "data:text/css,:root{overflow-y:hidden!important}";
const HOLD_BODY = "data:text/css,:root>body{overflow-y:hidden!important}";
// the values of touch-action that leave dragging down to the browser
const DRAGS_DOWN = /auto|manipulation|pan-y|pan-down/;
const SEARCH_PLACE = "[role=search], search";
const SEARCH_WORD = /(^|[^a-z])search([^a-z]|$)/i;
// an editor that draws its text itself types through a field nobody sees, and empties it
const UNSEEN_PX = 12;

const TYPING = ["input", "beforeinput", "paste", "keydown"];
const PLAIN_FIELDS = "textarea, input";

// What is typed to search is no loss. A longer text is never a search, whatever is around it, but
// for the box of the search sites themselves.
function isSearch(field) {
  if (field.matches("[type=search], [role=searchbox]")) {
    return true;
  }
  if (!field.matches("input, textarea[name=q]")) {
    return false;
  }
  const words = ["name", "aria-label", "placeholder"].map(name => field.getAttribute(name) ?? "");
  return (
    field.closest(SEARCH_PLACE) !== null ||
    (field.matches("[role=combobox]") && words.some(word => SEARCH_WORD.test(word)))
  );
}

export class MarsPullToReloadChild extends JSWindowActorChild {
  #pull = null;
  // the last scrolling that was no pull
  #scrolledAt = -Infinity;
  #movedAt = -Infinity;
  // where a finger that may pull is on the screen
  #touchedAt = null;
  #pulls = 0;
  #typedIn = new Set();

  handleEvent(event) {
    if (TYPING.includes(event.type)) {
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
        if (event.target === this.document && !this.#pull) {
          this.#scrolledAt = event.timeStamp;
        }
        break;
      case "touchstart":
        this.#touched(event);
        break;
      case "touchmove":
        this.#dragged(event);
        break;
      case "touchend":
        this.#touchedAt = null;
        this.#lift();
        break;
      case "touchcancel":
        this.#touchedAt = null;
        this.#cancel();
        break;
      case "pagehide":
        this.#end();
        this.sendAsyncMessage("Left");
        break;
    }
  }

  receiveMessage({ name, data: number }) {
    if (name === "HasText") {
      return this.#hasText();
    }
    // Over: the fingers were lifted, or the page is reloading already
    if (this.#pull?.number === number) {
      this.#end();
    }
    return undefined;
  }

  didDestroy() {
    this.#end();
  }

  #wheeled(event) {
    const { timeStamp: now } = event;
    const isNew = now - this.#movedAt > NEW_MOVE_AFTER_MS;
    this.#movedAt = now;
    if (event.deltaMode !== event.DOM_DELTA_PIXEL || event.defaultPrevented) {
      this.#cancel();
      return;
    }
    if (!this.#pull && isNew && event.deltaY < 0 && this.#mayPull(event)) {
      this.#begin();
    }
    if (this.#pull) {
      this.#moved(now, -event.deltaY, event.deltaX);
    } else {
      this.#scrolledAt = now;
    }
  }

  #touched(event) {
    this.#cancel();
    this.#touchedAt = null;
    if (event.touches.length === 1 && this.#mayPull(event) && !this.#isDrawnOn(event)) {
      const [{ screenX: x, screenY: y }] = event.touches;
      this.#touchedAt = { x, y };
    }
  }

  #dragged(event) {
    if (this.#touchedAt === null) {
      return;
    }
    const [{ screenX: x, screenY: y }] = event.touches;
    const [down, across] = [y - this.#touchedAt.y, x - this.#touchedAt.x];
    const isOther = event.touches.length !== 1 || event.defaultPrevented;
    // a tap doesn't move, and up is ordinary scrolling
    if (isOther || (!this.#pull && down < 0)) {
      this.#touchedAt = null;
      this.#cancel();
      return;
    }
    if (!this.#pull && down > 0) {
      this.#begin();
    }
    if (this.#pull) {
      this.#moved(event.timeStamp, down, across);
      this.#touchedAt = { x, y };
    }
  }

  #begin() {
    const { contentWindow: page, document } = this;
    const { overflowY } = page.getComputedStyle(document.documentElement);
    const sheet = overflowY === "visible" && document.body ? HOLD_BODY : HOLD_ROOT;
    this.#pull = { number: ++this.#pulls, down: 0, across: 0, sheet };
    page.windowUtils.loadSheetUsingURIString(sheet, page.windowUtils.USER_SHEET);
  }

  #moved(at, down, across) {
    const pull = this.#pull;
    pull.down += down;
    pull.across += across;
    const isAskew = Math.abs(pull.across) > Math.max(LEAST_ACROSS_PX, pull.down / STRAIGHT);
    if (pull.down <= 0 || isAskew) {
      this.#cancel();
      return;
    }
    this.sendAsyncMessage("Pulled", {
      number: pull.number,
      distance: pull.down,
      at,
      isTouch: this.#touchedAt !== null,
    });
  }

  #lift() {
    if (this.#pull) {
      this.sendAsyncMessage("Lifted", { number: this.#pull.number });
      this.#end();
    }
  }

  // Back at the top, or no pull after all
  #cancel() {
    if (this.#pull) {
      this.sendAsyncMessage("Cancelled", { number: this.#pull.number });
      this.#end();
    }
  }

  #end() {
    const { sheet } = this.#pull ?? {};
    const utils = this.contentWindow?.windowUtils;
    this.#pull = null;
    if (sheet && utils) {
      utils.removeSheetUsingURIString(sheet, utils.USER_SHEET);
    }
  }

  #mayPull(event) {
    const { contentWindow: page, document } = this;
    if (
      page.scrollY > 0 ||
      page.performance.now() - event.timeStamp > STALE_MS ||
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

  // Where someone typed, wherever on the page it is, and not what the site filled in
  #typed({ type, isTrusted, composedTarget: target, key, ctrlKey, altKey, metaKey }) {
    const isWord = type !== "keydown" || (key.length === 1 && !ctrlKey && !altKey && !metaKey);
    const field = target.nodeType === target.ELEMENT_NODE ? target : target.parentElement;
    if (!isTrusted || !isWord || !field || !this.#isWritable(field) || isSearch(field)) {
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

  #isWritable(field) {
    return (
      field.isContentEditable ||
      field.ownerDocument.designMode === "on" ||
      field.matches(PLAIN_FIELDS)
    );
  }

  #hasText() {
    return [...this.#typedIn].some(field => {
      const text = field.matches(PLAIN_FIELDS) ? field.value : field.textContent;
      return field.isConnected && (Boolean(text?.trim()) || this.#isUnseen(field));
    });
  }

  // Too small to read, see-through, off the page, or in something that cuts it down to nothing
  #isUnseen(field) {
    if (!field.checkVisibility({ opacityProperty: true, visibilityProperty: true })) {
      return true;
    }
    const { contentWindow: page } = this;
    const { left, right, bottom, width, height } = field.getBoundingClientRect();
    const isOffPage =
      right + page.scrollX <= 0 ||
      bottom + page.scrollY <= 0 ||
      left + page.scrollX >= page.document.documentElement.scrollWidth;
    return (
      isOffPage ||
      width < UNSEEN_PX ||
      height < UNSEEN_PX ||
      this.#someAbove(field.flattenedTreeParentNode, (node, style) => {
        const box = node.getBoundingClientRect();
        return (
          style.overflowX !== "visible" && (box.width < UNSEEN_PX || box.height < UNSEEN_PX)
        );
      })
    );
  }
}
