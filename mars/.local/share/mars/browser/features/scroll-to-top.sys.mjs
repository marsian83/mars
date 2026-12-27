// Scroll to top: a button over a page scrolled a few screens down, once it is scrolled back up
// a little, as that is when someone may be on the way there. The page's part
// (scroll-to-top-page.sys.mjs) says when, this draws it over the page, out of the site's reach.

import { inEveryPage, leavePage, putOverPage } from "resource://mars/pages.sys.mjs";
import { drawOverPages } from "resource://mars/windows.sys.mjs";

const BUTTON_CLASS = "mars-scroll-to-top";
const MOST_LIFT_PX = 300;
const PLACES = ["bottom_right", "bottom_center", "top_center"];

let place = PLACES[0];

export class MarsScrollToTopParent extends JSWindowActorParent {
  #button = null;

  receiveMessage({ name, data }) {
    if (name === "Place") {
      return { place, zoom: this.browsingContext.top.fullZoom };
    }
    if (name === "Show") {
      this.#show(Math.min(Math.max(Number(data) || 0, 0), MOST_LIFT_PX));
    } else if (name === "Hide") {
      this.#hide();
    }
    return undefined;
  }

  didDestroy() {
    this.#hide();
  }

  #show(lift) {
    const document = this.browsingContext.top.embedderElement?.ownerDocument;
    if (!document) {
      return;
    }
    if (this.#button?.isConnected) {
      this.#button.style.setProperty("--lift", `${lift}px`);
      return;
    }
    const button = document.createElement("button");
    button.className = BUTTON_CLASS;
    button.setAttribute("place", place);
    button.style.setProperty("--lift", `${lift}px`);
    button.title = "Scroll to top";
    button.ariaLabel = button.title;
    button.addEventListener("click", () => {
      this.sendAsyncMessage("ToTop");
      this.#hide();
    });
    // a click leaves the keyboard with the page
    button.addEventListener("mousedown", event => event.preventDefault());
    if (putOverPage(this, button)) {
      this.#button = button;
    }
  }

  #hide() {
    if (this.#button) {
      leavePage(this.#button);
      this.#button = null;
    }
  }
}

export function choose(choice) {
  const chosen = PLACES.includes(choice) ? choice : PLACES[0];
  if (chosen === place) {
    return;
  }
  place = chosen;
  for (const window of Services.wm.getEnumerator("navigator:browser")) {
    for (const button of window.document.querySelectorAll(`.${BUTTON_CLASS}`)) {
      button.setAttribute("place", place);
      // what is in the way there is known once the page scrolls
      button.style.setProperty("--lift", "0px");
    }
  }
}

export function start(undo, choice) {
  choose(choice);
  undo(drawOverPages(BUTTON_CLASS));
  undo(inEveryPage("ScrollToTop", "scroll-to-top", ["scroll", "scrollend", "pagehide"]));
}
