// A site can say that it works as an app: its manifest has a name, icons and a way to be shown without
// a browser around it. Then a card over the bottom of its page offers to install it (web-apps.sys.mjs).
//
// Most sites that say so are ones nobody wants as an app: a newspaper, a shop. So it is only for a site
// someone comes back to, once they have been on it for a moment, and its manifest is fetched only then.
// The card goes by itself and comes again a week later, a few times; closed, it never does.

import { siteName } from "resource://mars/addresses.sys.mjs";
import { leavePage } from "resource://mars/pages.sys.mjs";
import { styleOverPage } from "resource://mars/windows.sys.mjs";

const { ManifestObtainer } = ChromeUtils.importESModule(
  "moz-src:///dom/manifest/ManifestObtainer.sys.mjs"
);
const { PlacesUtils } = ChromeUtils.importESModule("resource://gre/modules/PlacesUtils.sys.mjs");
const { clearTimeout, setTimeout } = ChromeUtils.importESModule(
  "resource://gre/modules/Timer.sys.mjs"
);

const VISITS = 5;
const SETTLED_MS = 8000;
const STAYS_MS = 20_000;
const AGAIN_MS = 7 * 24 * 60 * 60 * 1000;
const MOST_TIMES = 3;
const LONGEST_NAME = 40;
const CARD = "mars-install-card";
// kept with the browser's other choices for a site, and cleared with them
const KEPT_AS = "mars.install-offer";
const NEVER = { never: true };

const siteChoices = Cc["@mozilla.org/content-pref/service;1"].getService(Ci.nsIContentPrefService2);

async function visitsTo({ host }) {
  const places = await PlacesUtils.promiseDBConnection();
  const [found] = await places.execute(
    `SELECT SUM(visit_count) AS visits FROM moz_places WHERE rev_host = :host`,
    { host: PlacesUtils.getReversedHost({ host }) }
  );
  return found.getResultByName("visits") ?? 0;
}

function offersMade(site) {
  const { promise, resolve } = Promise.withResolvers();
  let kept = {};
  siteChoices.getByDomainAndName(site, KEPT_AS, null, {
    handleResult: ({ value }) => {
      kept = JSON.parse(value);
    },
    handleError: () => {},
    handleCompletion: () => resolve(kept),
  });
  return promise;
}

const keep = (site, offers) => siteChoices.set(site, KEPT_AS, JSON.stringify(offers), null);

const isDue = ({ never, times = 0, last = 0 }) =>
  !never && times < MOST_TIMES && Date.now() - last > AGAIN_MS;

// The name of the app a page says it is, none when it doesn't.
async function appOn(browser) {
  const manifest = await ManifestObtainer.browserObtainManifest(browser).catch(() => null);
  const worksAlone = ["standalone", "minimal-ui", "fullscreen"].includes(manifest?.display);
  return worksAlone && manifest.icons?.length ? manifest.name || manifest.short_name : null;
}

function button(document, name, words, pressed) {
  const made = document.createElement("button");
  made.className = name;
  made.addEventListener("click", pressed);
  // the page keeps the keyboard
  made.addEventListener("mousedown", event => event.preventDefault());
  if (words) {
    made.textContent = words;
  }
  return made;
}

function card({ document, gBrowser }, tab, name, { install, close }) {
  const made = document.createElement("div");
  made.className = CARD;
  const icon = document.createElement("img");
  icon.alt = "";
  icon.src = gBrowser.getIcon(tab) || "chrome://global/skin/icons/defaultFavicon.svg";
  const words = document.createElement("div");
  words.className = "words";
  const title = document.createElement("span");
  title.className = "title";
  title.textContent = name.length > LONGEST_NAME ? `${name.slice(0, LONGEST_NAME)}…` : name;
  const site = document.createElement("span");
  site.className = "site";
  site.textContent = siteName(tab.linkedBrowser.currentURI);
  words.append(title, site);
  const closing = button(document, "close", "", close);
  closing.title = closing.ariaLabel = "Don't offer this again";
  made.append(icon, words, button(document, "install", "Install", install), closing);
  return made;
}

class Offers {
  #window;
  #how;
  #tab = null;
  #site = null;
  #waiting = 0;
  #card = null;
  #leaving = 0;

  constructor(window, how) {
    this.#window = window;
    this.#how = how;
    styleOverPage(window);
    window.gBrowser.addProgressListener(this);
  }

  QueryInterface = ChromeUtils.generateQI(["nsIWebProgressListener", "nsISupportsWeakReference"]);

  // of the tab in front, and when another comes there
  onLocationChange(progress) {
    if (!progress.isTopLevel) {
      return;
    }
    const { selectedTab: tab, currentURI: address } = this.#window.gBrowser;
    const site = address.schemeIs("https") || address.schemeIs("http") ? address.prePath : null;
    if (tab === this.#tab && site === this.#site) {
      return;
    }
    this.#clear();
    this.#tab = tab;
    this.#site = site;
    if (site) {
      this.#waiting = setTimeout(() => this.#consider().catch(console.error), SETTLED_MS);
    }
  }

  stop() {
    this.#clear();
    this.#window.gBrowser?.removeProgressListener(this);
  }

  #clear() {
    clearTimeout(this.#waiting);
    clearTimeout(this.#leaving);
    if (this.#card) {
      leavePage(this.#card);
      this.#card = null;
    }
  }

  async #consider() {
    const [tab, site] = [this.#tab, this.#site];
    const { linkedBrowser: browser } = tab;
    const isStillThere = () => tab === this.#tab && site === this.#site && !this.#window.closed;
    if (
      !browser.contentPrincipal.isOriginPotentiallyTrustworthy ||
      (await visitsTo(browser.currentURI)) < VISITS
    ) {
      return;
    }
    const made = await offersMade(site);
    if (!isDue(made) || (await this.#how.isInstalled(tab))) {
      return;
    }
    const name = await appOn(browser);
    if (!name || !isStillThere() || this.#window.document.fullscreenElement) {
      return;
    }
    keep(site, { times: (made.times ?? 0) + 1, last: Date.now() });
    this.#show(tab, site, name);
  }

  #show(tab, site, name) {
    this.#card = card(this.#window, tab, name, {
      install: () => {
        this.#clear();
        this.#how.install(tab).catch(console.error);
      },
      close: () => {
        keep(site, NEVER);
        this.#clear();
      },
    });
    tab.linkedBrowser.closest(".browserStack").append(this.#card);
    this.#card.addEventListener("mouseenter", () => clearTimeout(this.#leaving));
    this.#card.addEventListener("mouseleave", () => this.#leaveSoon());
    this.#leaveSoon();
  }

  #leaveSoon() {
    clearTimeout(this.#leaving);
    this.#leaving = setTimeout(() => this.#clear(), STAYS_MS);
  }
}

// how: isInstalled(tab) and install(tab). Gives back what takes the offers of the window back.
export function offerInstalling(window, how) {
  const offers = new Offers(window, how);
  return () => offers.stop();
}
