// The page's part of sign-in codes (sign-in-codes.sys.mjs): whether the field with the keyboard asks
// for a code (code-fields.sys.mjs), where it is, and filling it in.

import { asksForCode, boxesOf } from "resource://mars/features/code-fields.sys.mjs";

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

// how long a site gets to go to the next box by itself
const NEXT_BOX_MS = 150;
const LOOK_AGAIN_MS = 10;
const WHILE_ASKING = ["scroll", "resize", "input", "keydown", "pagehide"];
// a field smaller than this isn't one anybody sees
const SMALLEST_PX = 8;

export class MarsSignInCodesChild extends JSWindowActorChild {
  #field = null;
  #isTold = false;
  // ends the listening
  #asked = null;

  handleEvent({ type, composedTarget, relatedTarget, key }) {
    switch (type) {
      case "focusin":
        this.#entered(composedTarget);
        break;
      case "focusout":
        // from one box of a code to the next it stays
        if (this.#field && !(relatedTarget && boxesOf(this.#field).includes(relatedTarget))) {
          this.#leave();
        }
        break;
      case "keydown":
        if (key === "Escape") {
          this.#leave();
        }
        break;
      case "pagehide":
        this.#leave();
        break;
      default:
        this.#changed();
    }
  }

  receiveMessage({ name, data }) {
    if (name === "Where") {
      return this.#where();
    }
    return this.#fill(data);
  }

  didDestroy() {
    this.#stopListening();
  }

  #entered(field) {
    if (!asksForCode(field)) {
      return;
    }
    if (!this.#field) {
      this.#listen();
      this.sendAsyncMessage("Asks");
    }
    this.#field = field;
  }

  #leave() {
    if (!this.#field) {
      return;
    }
    this.#stopListening();
    this.sendAsyncMessage("Leaves");
  }

  #listen() {
    const { contentWindow: page, document } = this;
    this.#asked = new AbortController();
    const { signal } = this.#asked;
    for (const type of WHILE_ASKING) {
      page.addEventListener(type, this, {
        mozSystemGroup: true,
        capture: true,
        passive: true,
        signal,
      });
    }
    // a field taken out of the page doesn't say that it loses the keyboard
    const changes = new page.MutationObserver(() => {
      if (this.#field?.isConnected) {
        this.#changed();
      } else {
        this.#leave();
      }
    });
    changes.observe(document, { childList: true, subtree: true });
    signal.addEventListener("abort", () => changes.disconnect(), { once: true });
  }

  #stopListening() {
    this.#field = null;
    this.#asked?.abort();
    this.#asked = null;
  }

  // Told once per picture the page draws, however fast it scrolls
  #changed() {
    if (this.#isTold) {
      return;
    }
    this.#isTold = true;
    this.contentWindow.requestAnimationFrame(() => {
      this.#isTold = false;
      if (this.#field) {
        this.sendAsyncMessage("Changed");
      }
    });
  }

  // On the screen, as a frame in the page doesn't know where it is in it. Nowhere once something
  // is typed, or while nobody can see it.
  #where() {
    if (!this.#field?.isConnected) {
      return null;
    }
    const boxes = boxesOf(this.#field);
    if (boxes.some(box => box.value)) {
      return null;
    }
    const { left, top, width, height } =
      this.contentWindow.windowUtils.getElementBoundingScreenRect(boxes[0]);
    const isSeen =
      boxes[0].checkVisibility({ visibilityProperty: true }) &&
      Math.min(width, height) >= SMALLEST_PX;
    return isSeen ? { left, top, width, height, boxes: boxes.length } : null;
  }

  // As the browser fills in a password, which a site has to take. A code in boxes goes in letter by
  // letter, each where the site has the keyboard go next. False when the field has gone, or the
  // keyboard went somewhere the code has no business.
  async #fill(code) {
    if (!this.#field?.isConnected) {
      return false;
    }
    const boxes = boxesOf(this.#field);
    if (boxes.length === 1) {
      boxes[0].setUserInput(code);
      return true;
    }
    boxes[0].focus();
    let box = boxes[0];
    for (const [at, letter] of [...code].entries()) {
      if (at) {
        box = await this.#nextBox(box, boxes);
      }
      if (!box || box !== this.#focused() || !asksForCode(box)) {
        return false;
      }
      box.setUserInput(letter);
    }
    return true;
  }

  #focused() {
    let { activeElement: at } = this.document;
    while (at?.openOrClosedShadowRoot?.activeElement) {
      at = at.openOrClosedShadowRoot.activeElement;
    }
    return at;
  }

  // Once the site has gone there it has taken in the letter before. One that never goes is helped.
  async #nextBox(box, boxes) {
    for (let waited = 0; waited < NEXT_BOX_MS; waited += LOOK_AGAIN_MS) {
      await new Promise(resolve => setTimeout(resolve, LOOK_AGAIN_MS));
      if (this.#focused() !== box) {
        return this.#focused();
      }
    }
    const next = boxes[boxes.indexOf(box) + 1];
    next?.focus();
    return next;
  }
}
