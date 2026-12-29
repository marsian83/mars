// Websites as apps: a site in a window of its own, with its name and icon in the launcher and the
// dock. The browser can do this ("taskbar tabs") and ships with it off in Zen: it keeps the list, gets
// the icon, writes the launcher and opens the window. What is here is the rest:
//
//  - "Install as App" in the menus of a tab and of a page. The browser's own button is for a taskbar.
//    A site that says it works as an app is offered as one (web-app-offer.sys.mjs).
//  - Zen's sidebar is empty in such a window, so it isn't there. A strip at the top has what is left
//    to do (web-app-window.sys.mjs, web-app.css).
//  - An app has one window: starting it again goes to that one.
//  - An app is there as long as its launcher is. Someone can delete that anywhere, and the browser
//    wouldn't know, nor write it again for the site.

import { askHyprland, isOnHyprland } from "resource://mars/hyprland.sys.mjs";
import { showToast } from "resource://mars/toasts.sys.mjs";
import { inEveryWindow } from "resource://mars/windows.sys.mjs";
import { offerInstalling } from "resource://mars/features/web-app-offer.sys.mjs";
import { furnish } from "resource://mars/features/web-app-window.sys.mjs";

const { TaskbarTabs } = ChromeUtils.importESModule(
  "moz-src:///browser/components/taskbartabs/TaskbarTabs.sys.mjs"
);
const { TaskbarTabsUtils } = ChromeUtils.importESModule(
  "moz-src:///browser/components/taskbartabs/TaskbarTabsUtils.sys.mjs"
);
const { ShellService } = ChromeUtils.importESModule(
  "moz-src:///browser/components/shell/ShellService.sys.mjs"
);
const { PrivateBrowsingUtils } = ChromeUtils.importESModule(
  "resource://gre/modules/PrivateBrowsingUtils.sys.mjs"
);

const PREF = "browser.taskbarTabs.enabled";
const LOOK = "resource://mars/features/web-app.css";
const ITEM = "mars-install-as-app";
const LABEL = "Install as App";
const TAB_MENU = "tabContextMenu";
const PAGE_MENU = "contentAreaContextMenu";
// what each menu's item comes after
const PLACES = { [TAB_MENU]: "context_duplicateTabs", [PAGE_MENU]: "context-savepage" };

// the tab each menu was opened for: a menu forgets it as it closes
const asked = new WeakMap();
// what takes the offers of each window back
const offers = new WeakMap();

const isApp = window => TaskbarTabsUtils.isTaskbarTabWindow(window);
const canBeApp = address => /^https?$/.test(address?.scheme ?? "");

function windowOf(id) {
  return [...Services.wm.getEnumerator("navigator:browser")].find(
    window => !window.closed && TaskbarTabsUtils.getTaskbarTabIdFromWindow(window) === id
  );
}

// A window on Wayland can't come forward because it wants to.
function bringForward(window) {
  window.focus();
  if (isOnHyprland) {
    const name = window.document.documentElement.getAttribute("windowclass");
    askHyprland(`hl.dispatch(hl.dsp.focus({ window = "class:^${name}$" }))`);
  }
}

// The browser's own list has no way to ask for all of it.
async function appsKept() {
  const { path } = TaskbarTabsUtils.getTaskbarTabsFolder();
  const list = PathUtils.join(path, "taskbartabs.json");
  return (await IOUtils.exists(list)) ? (await IOUtils.readJSON(list)).taskbarTabs : [];
}

async function forgetThoseRemoved() {
  for (const { id, shortcutRelativePath: launcher } of await appsKept()) {
    // one without is being made just now
    if (!launcher || windowOf(id)) {
      continue;
    }
    const file = ShellService._getLinuxDesktopEntryPath(launcher.replace(/\.desktop$/, ""));
    if (!(await IOUtils.exists(file))) {
      await TaskbarTabs.removeTaskbarTab(id);
    }
  }
}

async function isInstalled(tab) {
  await forgetThoseRemoved();
  return Boolean(await TaskbarTabs.findTaskbarTab(tab.linkedBrowser.currentURI, tab.userContextId));
}

async function installAsApp(tab) {
  const { documentGlobal: window, linkedBrowser: browser } = tab;
  const { gBrowser } = window;
  await forgetThoseRemoved();
  const known = await TaskbarTabs.findTaskbarTab(browser.currentURI, tab.userContextId);
  const open = known && windowOf(known.id);
  if (open) {
    open.gBrowser.selectedBrowser.loadURI(browser.currentURI, {
      triggeringPrincipal: browser.contentPrincipal,
    });
    gBrowser.removeTab(tab);
    bringForward(open);
    return;
  }
  // a window goes with its last tab
  if (gBrowser.visibleTabs.every(other => other === tab)) {
    gBrowser.addTrustedTab(window.BROWSER_NEW_TAB_URL, { inBackground: true });
  }
  const { created, taskbarTab, window: app } = await TaskbarTabs.moveTabIntoTaskbarTab(tab);
  if (created) {
    showToast(app, "mars-web-app-added", { l10nArgs: { name: taskbarTab.name } });
  }
}

function tabFor(popup) {
  const window = popup.documentGlobal;
  if (popup.id === TAB_MENU) {
    const tab = window.TabContextMenu.contextTab;
    return tab?.multiselected ? null : tab;
  }
  const menu = window.gContextMenu;
  const isOnPageItself =
    menu?.shouldDisplay &&
    !(menu.onLink || menu.onImage || menu.onVideo || menu.onAudio || menu.onEditable) &&
    !menu.isTextSelected &&
    !menu.inFrame;
  return isOnPageItself ? window.gBrowser.getTabForBrowser(menu.browser) : null;
}

function showItem(event) {
  const popup = event.currentTarget;
  if (event.target === popup) {
    const tab = tabFor(popup);
    asked.set(popup, tab);
    popup.querySelector(`.${ITEM}`).hidden = !canBeApp(tab?.linkedBrowser.currentURI);
  }
}

function addItems(window) {
  const { document } = window;
  if (isApp(window) || PrivateBrowsingUtils.isWindowPrivate(window)) {
    return;
  }
  for (const [menu, place] of Object.entries(PLACES)) {
    const popup = document.getElementById(menu);
    const item = document.createXULElement("menuitem");
    item.className = ITEM;
    item.setAttribute("label", LABEL);
    item.addEventListener("command", () => {
      installAsApp(asked.get(popup)).catch(console.error);
    });
    document.getElementById(place).after(item);
    popup.addEventListener("popupshowing", showItem);
  }
}

function removeItems({ document }) {
  for (const item of document.querySelectorAll(`.${ITEM}`)) {
    item.parentElement.removeEventListener("popupshowing", showItem);
    item.remove();
  }
}

// Kept in the profile: when an app is what starts the browser, it is read long before this runs.
function switchOn(undo) {
  Services.prefs.setBoolPref(PREF, true);
  undo(() => Services.prefs.clearUserPref(PREF));
}

// For every window from its first picture on: an app's would have the sidebar for a moment.
function wearLook(undo) {
  const sheets = Cc["@mozilla.org/content/style-sheet-service;1"].getService(
    Ci.nsIStyleSheetService
  );
  const look = Services.io.newURI(LOOK);
  sheets.loadAndRegisterSheet(look, sheets.USER_SHEET);
  undo(() => sheets.unregisterSheet(look, sheets.USER_SHEET));
}

function openOnce(undo) {
  TaskbarTabs.openWindow = async function (app) {
    const open = windowOf(app.id);
    if (!open) {
      return Object.getPrototypeOf(this).openWindow.call(this, app);
    }
    bringForward(open);
    return open;
  };
  undo(() => delete TaskbarTabs.openWindow);
}

export function start(undo) {
  switchOn(undo);
  wearLook(undo);
  openOnce(undo);
  undo(
    inEveryWindow(
      window => {
        addItems(window);
        if (isApp(window)) {
          furnish(window).catch(console.error);
        } else if (!PrivateBrowsingUtils.isWindowPrivate(window)) {
          offers.set(window, offerInstalling(window, { isInstalled, install: installAsApp }));
        }
      },
      window => {
        removeItems(window);
        offers.get(window)?.();
        offers.delete(window);
      }
    )
  );
  forgetThoseRemoved().catch(console.error);
}
