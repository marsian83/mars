// The window of a website that is an app (web-apps.sys.mjs): the strip at its top and its title. The
// strip is in the place of Zen's own toolbar, so it hides as that does: in compact mode it is there
// while the pointer is at the top, else always. While the page is of another site it stays and says
// which, as there is no address bar to tell.

import { siteName } from "resource://mars/addresses.sys.mjs";

const { TaskbarTabs } = ChromeUtils.importESModule(
  "moz-src:///browser/components/taskbartabs/TaskbarTabs.sys.mjs"
);
const { TaskbarTabsUtils } = ChromeUtils.importESModule(
  "moz-src:///browser/components/taskbartabs/TaskbarTabsUtils.sys.mjs"
);

const STRIP = "mars-web-app-strip";
const PLACE = "zen-appcontent-navbar-container";
const AROUND = "zen-appcontent-navbar-wrapper";
const MENU = "mars-web-app-menu";
const AWAY = "mars-away";

function isAtHome(app, address) {
  if (!/^https?$/.test(address.scheme)) {
    return true;
  }
  try {
    return app.isScopeNavigable(address);
  } catch {
    // a number, or a name without an ending
    return app.scopes.some(({ hostname }) => hostname === address.host);
  }
}

function button(document, name, words, pressed) {
  const made = document.createElement("button");
  made.className = name;
  made.title = words;
  made.ariaLabel = words;
  made.addEventListener("click", pressed);
  // the page keeps the keyboard
  made.addEventListener("mousedown", event => event.preventDefault());
  return made;
}

async function remove(window, app) {
  const { prompt } = Services;
  const answer = prompt.confirmEx(
    window,
    `Remove ${app.name}?`,
    `${app.name} goes from your launcher and dock. You stay signed in to the site in Zen.`,
    prompt.BUTTON_POS_0 * prompt.BUTTON_TITLE_IS_STRING +
      prompt.BUTTON_POS_1 * prompt.BUTTON_TITLE_CANCEL,
    "Remove",
    null,
    null,
    null,
    {}
  );
  if (answer === 0) {
    await TaskbarTabs.removeTaskbarTab(app.id);
    window.close();
  }
}

function menu(window, app) {
  const { document, gBrowser } = window;
  const popup = document.createXULElement("menupopup");
  popup.id = MENU;
  const add = (label, chosen) => {
    const item = document.createXULElement("menuitem");
    item.setAttribute("label", label);
    item.addEventListener("command", chosen);
    popup.append(item);
  };
  add("Open in Zen", () => TaskbarTabs.ejectWindow(window).catch(console.error));
  add("Copy Link", () => {
    const { spec } = Services.io.createExposableURI(gBrowser.currentURI);
    Cc["@mozilla.org/widget/clipboardhelper;1"].getService(Ci.nsIClipboardHelper).copyString(spec);
  });
  popup.append(document.createXULElement("menuseparator"));
  add(`Remove ${app.name}…`, () => remove(window, app).catch(console.error));
  // Zen keeps its toolbar out while this is on it
  const around = document.getElementById(AROUND);
  popup.addEventListener("popupshowing", () => around.toggleAttribute("has-popup-menu", true));
  popup.addEventListener("popuphidden", () => around.toggleAttribute("has-popup-menu", false));
  document.getElementById("mainPopupSet").append(popup);
  return popup;
}

function strip(window, app) {
  const { document, gBrowser } = window;
  const made = document.createElement("div");
  made.className = STRIP;
  const back = button(document, "back", "Back", () => gBrowser.goBack());
  const forward = button(document, "forward", "Forward", () => gBrowser.goForward());
  const reload = button(document, "reload", "Reload", () => gBrowser.reload());
  const site = document.createElement("span");
  site.className = "site";
  const popup = menu(window, app);
  const more = button(document, "more", "More", () => popup.openPopup(more, "after_end", 0, 4));
  const close = button(document, "close", "Close", () => window.close());
  made.append(back, forward, reload, site, more, close);

  const update = () => {
    back.disabled = !gBrowser.canGoBack;
    forward.disabled = !gBrowser.canGoForward;
    const address = gBrowser.currentURI;
    const isAway = !isAtHome(app, address);
    document.documentElement.toggleAttribute(AWAY, isAway);
    site.textContent = isAway ? siteName(address) : app.name;
  };
  gBrowser.addProgressListener({ onLocationChange: update });
  update();
  return made;
}

// The page's title and the app's name, once each. The browser adds its own name.
function nameWindow({ gBrowser }, app) {
  gBrowser.getWindowTitleForBrowser = browser => {
    const title = browser.contentTitle.trim();
    if (!title) {
      return app.name;
    }
    return title.includes(app.name) ? title : `${title} — ${app.name}`;
  };
  gBrowser.updateTitlebar();
}

export async function furnish(window) {
  const app = await TaskbarTabs.getTaskbarTab(TaskbarTabsUtils.getTaskbarTabIdFromWindow(window));
  const place = window.document.getElementById(PLACE);
  if (window.closed || place.querySelector(`.${STRIP}`)) {
    return;
  }
  nameWindow(window, app);
  place.prepend(strip(window, app));
}
