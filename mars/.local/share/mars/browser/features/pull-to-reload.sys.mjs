// Pull to reload: scroll up with two fingers (or drag down on a touchscreen) from the top of a
// page. The page comes down with the fingers (pulled-page.sys.mjs), and letting go far enough
// reloads it. The page's part (pull-to-reload-page.sys.mjs) decides what is a pull.
//
// The browser doesn't learn when fingers leave a touchpad. Hyprland does, and Mars's mars-swipe
// plugin says so on its event socket, which is followed while a page is pulled and no longer.

import { inEveryPage } from "resource://mars/pages.sys.mjs";
import { UnixSocket, runtimeFile } from "resource://mars/unix-socket.sys.mjs";
import { inEveryWindow, styleOverPage } from "resource://mars/windows.sys.mjs";
import { PulledPage } from "resource://mars/features/pulled-page.sys.mjs";

const { clearTimeout, setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

const HYPRLAND = Services.env.get("HYPRLAND_INSTANCE_SIGNATURE");
const LIFTED = "marsscroll>>lifted";
// a flick doesn't last this long, and nobody rests so soon in one
const LEAST_MS = 250;
const FLICK_OVER_MS = 250;
// longer than anyone rests with a page pulled down
const MOST_REST_MS = 8000;
const FARTHEST_PX = 10_000;
// a frame that doesn't say in this time whether it has typed text counts as having some
const ANSWER_MS = 500;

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

// deaf: the socket is gone, and nobody would say when the fingers are lifted
function whenLifted({ lifted, deaf }) {
  let unfinished = "";
  return new UnixSocket(runtimeFile("hypr", HYPRLAND, ".socket2.sock"), {
    heard(text) {
      const lines = (unfinished + text).split("\n");
      unfinished = lines.pop();
      if (lines.includes(LIFTED)) {
        lifted();
      }
    },
    closed: deaf,
  });
}

export class MarsPullToReloadParent extends JSWindowActorParent {
  #page = null;
  // the page numbers its pulls: what it said of one before it heard that it was over comes late
  #number = 0;
  #over = 0;
  // by the fingers' own clock: a busy page tells of them late, and all at once or far apart
  #beganAt = 0;
  #movedAt = 0;
  #lift = null;
  #waiting = 0;
  #isGone = false;

  receiveMessage({ name, data }) {
    // only the page itself is pulled; the frames in it are here for their typed text
    if (this.browsingContext !== this.browsingContext.top) {
      return;
    }
    const number = Number(data?.number) || 0;
    if (name === "Left") {
      this.#drop();
    } else if (number <= this.#over) {
      this.sendAsyncMessage("Over", number);
    } else if (name === "Pulled") {
      const distance = Math.min(Math.max(Number(data.distance) || 0, 0), FARTHEST_PX);
      this.#pull(number, distance, Number(data.at) || 0, Boolean(data.isTouch));
    } else if (name === "Lifted" && number === this.#number) {
      this.#letGo().catch(console.error);
    } else if (name === "Cancelled" && number === this.#number) {
      this.#end()?.close();
    }
  }

  didDestroy() {
    this.#isGone = true;
    this.#drop();
  }

  hasText() {
    const { promise, resolve } = Promise.withResolvers();
    setTimeout(resolve, ANSWER_MS, true);
    // a frame that is gone has nothing to lose, and one that fails may have
    this.sendQuery("HasText").then(resolve, () => resolve(!this.#isGone));
    return promise;
  }

  #pull(number, distance, at, isTouch) {
    if (!this.#page || number !== this.#number) {
      const browser = this.browsingContext.embedderElement;
      this.#number = number;
      const canTell = isTouch || HYPRLAND;
      this.#page = browser && canTell ? PulledPage.begin(browser) : null;
      if (!this.#page) {
        this.#end();
        return;
      }
      this.#beganAt = at;
      if (!isTouch) {
        this.#lift = whenLifted({
          lifted: () => this.#letGo().catch(console.error),
          deaf: () => this.#lift && this.#end()?.close(),
        });
      }
    }
    this.#movedAt = at;
    this.#page.pull(distance);
    this.#wait(isTouch);
  }

  // The word that the fingers were lifted can be missed: a flick is over before anyone listens,
  // and a touch ends unheard when the page takes away what was touched. Then the page goes back,
  // as only letting go reloads.
  #wait(isTouch) {
    clearTimeout(this.#waiting);
    const isFlick = !isTouch && this.#movedAt - this.#beganAt < LEAST_MS;
    this.#waiting = setTimeout(
      () => this.#end()?.close(),
      isFlick ? FLICK_OVER_MS : MOST_REST_MS
    );
  }

  #end() {
    const page = this.#page;
    this.#forget();
    this.sendAsyncMessage("Over", this.#number);
    return page;
  }

  async #letGo() {
    if (!this.#page) {
      return;
    }
    const isPull = this.#page.isFarEnough && this.#movedAt - this.#beganAt >= LEAST_MS;
    const page = this.#end();
    page.letGo();
    if (isPull && (await this.#mayReload())) {
      page.reload();
    } else {
      page.close();
    }
  }

  async #mayReload() {
    const context = this.browsingContext;
    const document = this.manager;
    if (await this.#anyFrameHasText(context)) {
      // the question goes away with the page it is about
      const agreed = await agreedToReload(context).catch(() => false);
      return agreed && document.isCurrentGlobal;
    }
    return document.isCurrentGlobal;
  }

  // The page is gone in the middle of a pull.
  #drop() {
    this.#page?.remove();
    this.#forget();
  }

  #forget() {
    this.#page = null;
    this.#over = this.#number;
    clearTimeout(this.#waiting);
    // closing it says that it is closed
    const lift = this.#lift;
    this.#lift = null;
    lift?.close();
  }

  // Only the frames someone has typed in or scrolled have this actor, so asking wakes none.
  async #anyFrameHasText(context) {
    const answers = context
      .getAllBrowsingContextsInSubtree()
      .map(frame => frame.currentWindowGlobal?.getExistingActor("MarsPullToReload")?.hasText());
    return (await Promise.all(answers)).includes(true);
  }
}

export function start(undo) {
  undo(
    inEveryWindow(styleOverPage, window => {
      for (const { linkedBrowser } of window.gBrowser.tabs) {
        PulledPage.of(linkedBrowser)?.remove();
      }
    })
  );
  undo(
    inEveryPage(
      "PullToReload",
      "pull-to-reload",
      [
        "wheel",
        "scroll",
        "touchstart",
        "touchmove",
        "touchend",
        "touchcancel",
        // all that tells of typing: an editor may take any of them and write the text itself
        "input",
        "beforeinput",
        "paste",
        "keydown",
        "pagehide",
      ],
      { allFrames: true }
    )
  );
}
