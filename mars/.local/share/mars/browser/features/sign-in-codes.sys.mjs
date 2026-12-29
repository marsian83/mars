// Sign-in codes: when a code has come by mail or on the phone, it is offered under the field that
// asks for one, and a click fills it in. mars-core reads the codes out of the notifications, and
// has only the newest, for ten minutes. The page's part (sign-in-codes-page.sys.mjs) knows the
// field. The page itself hears nothing of a code before the click.
//
// Someone who wants a code that isn't theirs has to get that click, so the offer is drawn by the
// browser, out of the page's reach, names the site the code would go to, and isn't there for:
//  - a frame of another site, as an advert could have a field of its own where the page's is. Only
//    a message that names that very site makes it one's bank.
//  - a page others can listen to, or a tab that isn't in front.
//  - a click that comes right after it came or moved, or one of many: it isn't meant for it.

import { follow, latest } from "resource://mars/mars-core.sys.mjs";
import { inEveryPage, leavePage, putOverPage } from "resource://mars/pages.sys.mjs";
import { drawOverPages } from "resource://mars/windows.sys.mjs";

const TOPIC = "notify.code";
const OFFER_CLASS = "mars-sign-in-code";
const GAP_PX = 6;
const EDGE_PX = 8;
const TOO_SOON_MS = 500;
const LONGEST_NAME = 60;

// the pages whose code field has the keyboard
const asking = new Set();
// when the last code filled in came: it works once
let usedAt = 0;

// A whole ending such as co.uk is nobody's site.
function isSite(domain) {
  try {
    return Boolean(Services.eTLD.getBaseDomainFromHost(domain));
  } catch {
    return false;
  }
}

function codeFor(page) {
  const offered = latest(TOPIC);
  const { documentPrincipal: site } = page;
  if (!offered?.code || offered.ts === usedAt || !site.isOriginPotentiallyTrustworthy) {
    return null;
  }
  // a message can say which site its code is for ("@example.com #123456")
  const { domain } = offered;
  if (!domain) {
    return isOfPageInFront(page) ? offered : null;
  }
  const host = site.URI?.asciiHost ?? "";
  return isSite(domain) && (host === domain || host.endsWith(`.${domain}`)) ? offered : null;
}

// Whether a page, and every one it is in, is of the site in the address bar
function isOfPageInFront(page) {
  const { siteOriginNoSuffix: site } = page.documentPrincipal;
  for (let around = page.browsingContext.parent; around; around = around.parent) {
    if (around.currentWindowGlobal?.documentPrincipal.siteOriginNoSuffix !== site) {
      return false;
    }
  }
  return true;
}

// The part of its address nobody else can have, as the address bar writes it: a long one begins with
// whatever its owner likes.
function nameOf({ documentPrincipal: { URI: address } }) {
  try {
    return Services.io.newURI(`https://${Services.eTLD.getBaseDomain(address)}`).displayHost;
  } catch {
    // a number, or a name without an ending
    return address.displayHost;
  }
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
    const fits = field?.boxes === 1 || field?.boxes === offered?.code.length;
    if (!offered || !fits || !this.browsingContext?.top.isActive) {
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
    const site = document.createElement("span");
    site.className = "site";
    site.textContent = `Fill in on ${nameOf(this.manager)}`;
    const source = document.createElement("span");
    source.className = "source";
    const sender = !hidden && from && from !== app ? `${from} · ${app}` : app;
    source.textContent = `From ${sender.slice(0, LONGEST_NAME)}`;
    button.append(title, site, source);
    button.ariaLabel = `${site.textContent} the code ${source.textContent}`;
    button.addEventListener("click", () => {
      const waited = Date.now() - this.#stillSince;
      this.#stillSince = Date.now();
      if (waited > TOO_SOON_MS) {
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
    const before = usedAt;
    usedAt = ts;
    updateAll();
    if (!(await this.sendQuery("Fill", code).catch(() => false)) && usedAt === ts) {
      usedAt = before;
      updateAll();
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

function updateAll() {
  for (const actor of [...asking]) {
    actor.update();
  }
}

export function start(undo) {
  undo(drawOverPages(OFFER_CLASS));
  undo(() => asking.clear());
  undo(follow(TOPIC, updateAll));
  undo(inEveryPage("SignInCodes", "sign-in-codes", ["focusin", "focusout"], { allFrames: true }));
}
