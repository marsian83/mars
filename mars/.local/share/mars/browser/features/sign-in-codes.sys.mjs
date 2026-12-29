// Sign-in codes: when a code has come by mail or on the phone, it is offered under the field that
// asks for one, and a click fills it in. mars-core reads the codes out of the notifications, and
// has only the newest, for ten minutes. The page's part (sign-in-codes-page.sys.mjs) knows the
// field. The page itself hears nothing of a code before the click.

import { follow, latest } from "resource://mars/mars-core.sys.mjs";
import { inEveryPage, leavePage, putOverPage } from "resource://mars/pages.sys.mjs";
import { drawOverPages } from "resource://mars/windows.sys.mjs";

const TOPIC = "notify.code";
const OFFER_CLASS = "mars-sign-in-code";
const GAP_PX = 6;
const EDGE_PX = 8;
// a click on its way to the page isn't one on an offer that came, or that the page moved, under it
const TOO_SOON_MS = 400;

// the pages whose code field has the keyboard
const asking = new Set();
// when the last code filled in came: it works once
let usedAt = 0;

function codeFor(page) {
  const offered = latest(TOPIC);
  const { documentPrincipal: site } = page;
  if (!offered?.code || offered.ts === usedAt || !site.isOriginPotentiallyTrustworthy) {
    return null;
  }
  // a message can say which site its code is for ("@example.com #123456")
  const host = site.URI?.asciiHost ?? "";
  const { domain } = offered;
  return !domain || host === domain || host.endsWith(`.${domain}`) ? offered : null;
}

// The site a field is on when that isn't the one in the address bar: a bank's own page in a shop's,
// or someone's who has no business with the code
function otherSite(page) {
  const { documentPrincipal: site, browsingContext } = page;
  const shown = browsingContext.top.currentWindowGlobal.documentPrincipal;
  return site.siteOriginNoSuffix === shown.siteOriginNoSuffix ? null : site.URI?.host;
}

// in threes, as people read them
const spaced = code => (/^\d{6}$/.test(code) ? `${code.slice(0, 3)} ${code.slice(3)}` : code);

export class MarsSignInCodesParent extends JSWindowActorParent {
  #offer = null;
  #stillSince = 0;

  receiveMessage({ name }) {
    if (name === "Asks") {
      asking.add(this);
      this.update();
    } else if (name === "Changed" && asking.has(this)) {
      this.update();
    } else if (name === "Leaves") {
      this.withdraw();
    }
  }

  didDestroy() {
    this.withdraw();
  }

  withdraw() {
    asking.delete(this);
    this.#remove();
  }

  async update() {
    const field = codeFor(this.manager) && (await this.sendQuery("Where").catch(() => null));
    // it may have come, gone or been used while the page answered
    const offered = asking.has(this) && field ? codeFor(this.manager) : null;
    if (!offered || !this.browsingContext?.top.isActive) {
      this.#remove();
      return;
    }
    if (this.#offer?.at !== offered.ts || this.#offer.isHidden !== offered.hidden) {
      this.#remove();
      this.#draw(offered);
    }
    this.#place(field);
  }

  #draw({ code, app, from, hidden, ts }) {
    const document = this.browsingContext.top.embedderElement.ownerDocument;
    const button = document.createElement("button");
    button.className = OFFER_CLASS;
    const title = document.createElement("span");
    title.className = "code";
    // while others see the screen, the code isn't on it
    title.textContent = hidden ? "Fill in code" : spaced(code);
    const source = document.createElement("span");
    source.className = "source";
    const other = otherSite(this.manager);
    if (other) {
      source.textContent = `For ${other}`;
    } else {
      source.textContent = !hidden && from && from !== app ? `${app} · ${from}` : `From ${app}`;
    }
    button.append(title, source);
    button.ariaLabel = `Fill in the code from ${app}`;
    button.addEventListener("click", () => {
      if (Date.now() - this.#stillSince > TOO_SOON_MS) {
        this.#fill(code, ts);
      }
    });
    // the field keeps the keyboard
    button.addEventListener("mousedown", event => event.preventDefault());
    if (putOverPage(this, button)) {
      this.#offer = { button, at: ts, isHidden: hidden };
    }
  }

  async #fill(code, ts) {
    this.#remove();
    if (await this.sendQuery("Fill", code).catch(() => false)) {
      usedAt = ts;
    }
  }

  // Under the field, or over it where there is no room, and within the page
  #place(field) {
    const button = this.#offer?.button;
    if (!button) {
      return;
    }
    const window = button.documentGlobal;
    const page = button.parentElement.getBoundingClientRect();
    const left = field.left - window.mozInnerScreenX - page.left;
    const top = field.top - window.mozInnerScreenY - page.top;
    const isInSight = top + field.height > 0 && top < page.height;
    const { offsetWidth: width, offsetHeight: height } = button;
    const under = top + field.height + GAP_PX;
    const isOver = under + height + EDGE_PX > page.height;
    const x = Math.max(EDGE_PX, Math.min(left, page.width - width - EDGE_PX));
    button.toggleAttribute("over", isOver);
    button.toggleAttribute("out-of-sight", !isInSight);
    const y = isOver ? top - GAP_PX - height : under;
    const place = `${x}px ${y}px`;
    if (button.style.translate !== place) {
      button.style.translate = place;
      this.#stillSince = Date.now();
    }
  }

  #remove() {
    if (this.#offer) {
      leavePage(this.#offer.button);
      this.#offer = null;
    }
  }
}

export function start(undo) {
  undo(drawOverPages(OFFER_CLASS));
  undo(() => asking.clear());
  undo(
    follow(TOPIC, () => {
      for (const actor of [...asking]) {
        actor.update();
      }
    })
  );
  undo(inEveryPage("SignInCodes", "sign-in-codes", ["focusin", "focusout"], { allFrames: true }));
}
