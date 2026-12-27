// Pull to reload: scroll up with two fingers (or drag down on a touchscreen) from the top of a
// page. An arrow comes down with the page as the browser stretches it, and at the end of its way
// the page reloads. The page's part (pull-to-reload-page.sys.mjs) decides what is a pull; this
// draws it and reloads.

import { inEveryPage, leavePage, putOverPage } from "resource://mars/pages.sys.mjs";
import { drawOverPages } from "resource://mars/windows.sys.mjs";

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

const CHIP_CLASS = "mars-pull-to-reload";
const SVG = "http://www.w3.org/2000/svg";
const ARROW = "M13 8a5 5 0 1 1-1.6-3.7L13 5.8M13 2.6v3.2H9.8";

// a frame that doesn't say in this time whether it has typed text counts as having some
const ANSWER_MS = 500;
// the arrow turns no longer than this for a page that is slow, or isn't reloading after all: the
// site or the browser may ask first, and be told no
const TURNS_MS = 8000;

function chipIn(document) {
  const chip = document.createElement("div");
  chip.className = CHIP_CLASS;
  const drawing = document.createElementNS(SVG, "svg");
  drawing.setAttribute("viewBox", "0 0 16 16");
  const arrow = document.createElementNS(SVG, "path");
  arrow.setAttribute("d", ARROW);
  drawing.append(arrow);
  chip.append(drawing);
  return chip;
}

async function agreedToReload(browsingContext) {
  const { prompt } = Services;
  const answer = await prompt.asyncConfirmEx(
    browsingContext,
    prompt.MODAL_TYPE_TAB,
    "Reload this page?",
    "What you typed here may be lost.",
    prompt.BUTTON_POS_0 * prompt.BUTTON_TITLE_IS_STRING +
      prompt.BUTTON_POS_1 * prompt.BUTTON_TITLE_CANCEL,
    "Reload",
    null,
    null,
    null,
    false
  );
  return answer.get("buttonNumClicked") === 0;
}

// When a tab was reloaded by a pull, and last heard of that movement since: the fingers may go on
// while the new page is there, and it can't know that their pull is over.
const reloadedAt = new WeakMap();
const SAME_MOVE_MS = 1500;

const after = (ms, value) => new Promise(resolve => setTimeout(resolve, ms, value));

export class MarsPullToReloadParent extends JSWindowActorParent {
  #chip = null;
  // the tab, once this page's pull has reloaded it
  #reloaded = null;
  #isAsking = false;

  receiveMessage({ name, data }) {
    // only the page itself pulls; the frames in it are here for their typed text
    if (this.browsingContext !== this.browsingContext.top) {
      return;
    }
    if ((name === "Pulled" || name === "Reload") && this.#isSpent()) {
      this.sendAsyncMessage("Spent");
      return;
    }
    if (name === "Pulled") {
      this.#show(Math.min(Math.max(Number(data) || 0, 0), 1));
    } else if (name === "Still") {
      this.#chip?.toggleAttribute("still", true);
    } else if (name === "LetGo") {
      this.#hide();
    } else if (name === "Reload") {
      this.#reload();
    }
  }

  didDestroy() {
    // a slow site takes its time to answer, and the fingers may still go on when it does
    if (this.#reloaded) {
      reloadedAt.set(this.#reloaded, ChromeUtils.now());
    }
    this.#hide();
  }

  hasText() {
    return Promise.race([this.sendQuery("HasText"), after(ANSWER_MS, true)]);
  }

  #isSpent() {
    if (this.#reloaded) {
      return true;
    }
    const browser = this.browsingContext.embedderElement;
    const now = ChromeUtils.now();
    if (now - (reloadedAt.get(browser) ?? -Infinity) > SAME_MOVE_MS) {
      return false;
    }
    reloadedAt.set(browser, now);
    return true;
  }

  #show(share) {
    if (!this.#chip?.isConnected) {
      const document = this.browsingContext.embedderElement?.ownerDocument;
      const chip = document && chipIn(document);
      if (!chip || !putOverPage(this, chip)) {
        return;
      }
      this.#chip = chip;
    }
    this.#chip.style.setProperty("--pulled", share);
    this.#chip.toggleAttribute("still", false);
  }

  // Only the frames someone has typed in or scrolled have this actor, so asking wakes none.
  async #anyFrameHasText() {
    const answers = this.browsingContext
      .getAllBrowsingContextsInSubtree()
      .map(frame => frame.currentWindowGlobal?.getExistingActor("MarsPullToReload")?.hasText());
    const settled = await Promise.allSettled(answers);
    return settled.some(({ value }) => value === true);
  }

  async #reload() {
    this.#show(1);
    if (this.#isAsking) {
      return;
    }
    const context = this.browsingContext;
    this.#isAsking = true;
    const agreed = !(await this.#anyFrameHasText()) || (await agreedToReload(context));
    this.#isAsking = false;
    if (!agreed) {
      this.#hide();
      return;
    }
    const chip = this.#chip;
    chip?.toggleAttribute("reloading", true);
    if (context.embedderElement) {
      this.#reloaded = context.embedderElement;
      reloadedAt.set(this.#reloaded, ChromeUtils.now());
      this.#reloaded.reload();
    }
    await after(TURNS_MS);
    this.#reloaded = null;
    if (chip && chip === this.#chip) {
      this.#hide();
    }
  }

  #hide() {
    if (this.#chip) {
      leavePage(this.#chip);
      this.#chip = null;
    }
  }
}

export function start(undo) {
  undo(drawOverPages(CHIP_CLASS));
  undo(
    inEveryPage(
      "PullToReload",
      "pull-to-reload",
      [
        "wheel",
        "scroll",
        "scrollend",
        "touchstart",
        "touchmove",
        "touchend",
        "touchcancel",
        "input",
        "pagehide",
      ],
      { allFrames: true }
    )
  );
}
