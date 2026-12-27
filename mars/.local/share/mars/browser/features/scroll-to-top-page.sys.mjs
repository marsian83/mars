// The page's part of scroll to top (scroll-to-top.sys.mjs).

const FAR_IN_SCREENS = 3;
const NEAR_IN_SCREENS = 1;
// how far one way counts as going that way, and not as a finger settling
const TURNED_PX = 80;
// the button's own, in the window's pixels (over-page.css)
const MARGIN_PX = 24;
const SIZE_PX = 40;
const GAP_PX = 12;
// something taller in the corner is a side panel, not a button to stand on
const TALLEST_PX = 160;

export class MarsScrollToTopChild extends JSWindowActorChild {
  #shown = false;
  // it was clicked: the page is on its way up, and the button gone
  #isUsed = false;
  #at = 0;
  // where the page last turned the other way
  #turnedAt = 0;
  #goingUp = false;

  handleEvent({ type, target }) {
    if (type === "pagehide") {
      this.#show(false);
    } else if (target === this.document) {
      this.#scrolled();
      // a header that hides on the way down has come back in by now
      if (type === "scrollend" && this.#shown) {
        this.#place();
      }
    }
  }

  receiveMessage() {
    this.#isUsed = true;
    const { contentWindow: page } = this;
    const still = page.matchMedia("(prefers-reduced-motion: reduce)").matches;
    page.scrollTo({ top: 0, behavior: still ? "instant" : "smooth" });
  }

  #scrolled() {
    const { scrollY: at, innerHeight: screen } = this.contentWindow;
    const goingUp = at < this.#at;
    if (goingUp !== this.#goingUp) {
      this.#goingUp = goingUp;
      this.#turnedAt = this.#at;
    }
    this.#at = at;
    if (at < NEAR_IN_SCREENS * screen) {
      this.#show(false);
    } else if (Math.abs(at - this.#turnedAt) > TURNED_PX) {
      this.#show(goingUp && (this.#shown || at > FAR_IN_SCREENS * screen));
    }
  }

  async #show(shown) {
    if (shown === this.#shown) {
      return;
    }
    this.#shown = shown;
    this.#isUsed = false;
    if (shown) {
      await this.#place();
    } else {
      this.sendAsyncMessage("Hide");
    }
  }

  async #place() {
    const { place, zoom } = await this.sendQuery("Place");
    if (this.#shown && !this.#isUsed) {
      this.sendAsyncMessage("Show", this.#lift(place, zoom) * zoom);
    }
  }

  // How far the button moves in from the page's edge, in the page's pixels, to clear what the site
  // keeps there: a chat button, a cookie bar, a player, a header that stays.
  #lift(place, zoom) {
    const { contentWindow: page, document } = this;
    const { clientWidth: width } = document.documentElement;
    const [margin, size, gap] = [MARGIN_PX, SIZE_PX, GAP_PX].map(length => length / zoom);
    const isTop = place === "top_center";
    const left = place === "bottom_right" ? width - margin - size : (width - size) / 2;
    const top = isTop ? margin : page.innerHeight - margin - size;
    let taken = 0;
    for (const x of [left, left + size / 2, left + size]) {
      for (const y of [top, top + size / 2, top + size]) {
        const kept = this.#keptAt(x, y)?.getBoundingClientRect();
        if (kept && kept.height * zoom <= TALLEST_PX) {
          taken = Math.max(taken, isTop ? kept.bottom : page.innerHeight - kept.top);
        }
      }
    }
    return taken ? Math.max(0, taken + gap - margin) : 0;
  }

  #keptAt(x, y) {
    const { contentWindow: page, document } = this;
    let node = document.elementFromPoint(x, y);
    while (node && node !== document.documentElement) {
      if (["fixed", "sticky"].includes(page.getComputedStyle(node).position)) {
        return node;
      }
      node = node.flattenedTreeParentNode;
    }
    return null;
  }
}
