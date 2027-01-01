// The page's part of a screenshot of a whole page (whole-page.sys.mjs): how long it is, or which part of
// it is long, and getting it ready to be drawn.

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

// a page that is a line longer than the screen isn't worth another picture
const LONGER = 1.15;
// a part of the page that scrolls is what the page is about when it takes up this much of it
const MAIN = 0.3;
const PICTURES_MS = 3000;
const SETTLES_MS = 80;

const goesOn = element => element.scrollHeight > element.clientHeight * LONGER;
const after = time => new Promise(resolve => setTimeout(resolve, time));

export class MarsWholePageChild extends JSWindowActorChild {
  #scroller = null;
  #wasAt = 0;
  #late = [];

  receiveMessage({ name, data }) {
    switch (name) {
      case "IsLong":
        return goesOn(this.document.scrollingElement) || Boolean(this.#mainScroller());
      case "GetReady":
        return this.#getReady();
      case "ScrollTo":
        return this.#scrollTo(data);
      case "Done":
        this.#putBack();
    }
    return undefined;
  }

  #inTheMiddle() {
    const { innerWidth: width, innerHeight: height } = this.contentWindow;
    const point = [width / 2, height / 2];
    let found = this.document.elementFromPoint(...point);
    let inside = found?.openOrClosedShadowRoot?.elementFromPoint(...point);
    while (inside && inside !== found) {
      found = inside;
      inside = found.openOrClosedShadowRoot?.elementFromPoint(...point);
    }
    return found;
  }

  // Up from the middle of the page, as the pages that keep still have what they are about there
  #mainScroller() {
    const { contentWindow: page, document } = this;
    const enough = page.innerWidth * page.innerHeight * MAIN;
    for (
      let node = this.#inTheMiddle();
      node && node !== document.documentElement;
      node = node.flattenedTreeParentNode
    ) {
      if (
        node.nodeType === node.ELEMENT_NODE &&
        goesOn(node) &&
        ["auto", "scroll"].includes(page.getComputedStyle(node).overflowY) &&
        node.clientWidth * node.clientHeight > enough
      ) {
        return node;
      }
    }
    return null;
  }

  async #getReady() {
    const { contentWindow: page, document } = this;
    await this.#loadPictures();
    const { scrollingElement: whole } = document;
    const sharpness = page.devicePixelRatio;
    this.#scroller = goesOn(whole) ? null : this.#mainScroller();
    if (!this.#scroller) {
      return { width: whole.clientWidth, height: whole.scrollHeight, sharpness };
    }
    this.#wasAt = this.#scroller.scrollTop;
    const { left, top } = this.#scroller.getBoundingClientRect();
    const { clientLeft, clientTop, clientWidth, clientHeight, scrollHeight } = this.#scroller;
    return {
      width: clientWidth,
      height: scrollHeight,
      sharpness,
      // from the top of the page, not of what is seen of it
      scroller: {
        left: left + clientLeft + page.scrollX,
        top: top + clientTop + page.scrollY,
        height: clientHeight,
      },
    };
  }

  // Those a page loads only as they come near the screen
  async #loadPictures() {
    this.#late = [...this.document.images].filter(({ loading }) => loading === "lazy");
    for (const picture of this.#late) {
      picture.loading = "eager";
    }
    const loaded = this.#late.map(picture => picture.decode());
    await Promise.race([Promise.allSettled(loaded), after(PICTURES_MS)]);
  }

  // Where it got to, once what such a part makes only as it comes into view is there. A tab that isn't
  // in front hardly ever draws, so it isn't waited for.
  async #scrollTo(top) {
    this.#scroller.scrollTo({ top, behavior: "instant" });
    const drawn = new Promise(next => this.contentWindow.requestAnimationFrame(next));
    await Promise.race([drawn, after(SETTLES_MS)]);
    await after(SETTLES_MS);
    return this.#scroller.scrollTop;
  }

  #putBack() {
    this.#scroller?.scrollTo({ top: this.#wasAt, behavior: "instant" });
    this.#scroller = null;
    for (const picture of this.#late.splice(0)) {
      picture.loading = "lazy";
    }
  }
}
