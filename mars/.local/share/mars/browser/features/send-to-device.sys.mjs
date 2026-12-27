// Send to a linked phone or tablet from the right-click menu: a link, an image, the selected text,
// or the page when there is none of those. mars-core sends it (link.send), as the Devices panel
// does. With one device linked the item names it, with more it opens a list, with none it isn't
// there.

import { follow, leave, run } from "resource://mars/mars-core.sys.mjs";
import { inEveryWindow } from "resource://mars/windows.sys.mjs";

const { PrivateBrowsingUtils } = ChromeUtils.importESModule(
  "resource://gre/modules/PrivateBrowsingUtils.sys.mjs"
);
const { XPCOMUtils } = ChromeUtils.importESModule("resource://gre/modules/XPCOMUtils.sys.mjs");

const lazy = {};
XPCOMUtils.defineLazyServiceGetters(lazy, {
  alerts: ["@mozilla.org/alerts-service;1", Ci.nsIAlertsService],
  fileNames: ["@mozilla.org/mime;1", Ci.nsIMIMEService],
  temporaryFiles: [
    "@mozilla.org/uriloader/external-helper-app-service;1",
    Ci.nsPIExternalAppLauncher,
  ],
  trackers: ["@mozilla.org/url-query-string-stripper;1", Ci.nsIURLQueryStringStripper],
});

const MENU = "contentAreaContextMenu";
const ITEM_CLASS = "mars-send-to-device";
const WORDS = "mars";
const ICON = "resource://mars/icons/mars-link.svg";

const linkedDevices = () =>
  (follow("link")?.devices ?? []).filter(device => device.link !== "");

const isWebAddress = address => /^https?:/i.test(address ?? "");

function withoutTrackers(address) {
  const uri = Services.io.newURI(address);
  try {
    return (lazy.trackers.stripForCopyOrShare(uri) ?? uri).spec;
  } catch {
    return uri.spec;
  }
}

// The image as the page shows it, from the browser's cache where it has it: a site that wants a
// login or a referrer wouldn't give it to anyone else. The file goes when the browser closes, as
// a device takes its time to fetch it.
async function savedImage(menu) {
  const { browser, contentData, mediaURL, principal } = menu;
  menu.window.urlSecurityCheck(mediaURL, principal);
  const uri = Services.io.newURI(mediaURL);
  const isPrivate = PrivateBrowsingUtils.isBrowserPrivate(browser);

  const file = Services.dirsvc.get("TmpD", Ci.nsIFile);
  const leaf =
    uri instanceof Ci.nsIURL ? Services.textToSubURI.unEscapeURIForUI(uri.fileName) : "";
  file.append(
    lazy.fileNames.validateFileNameForSaving(
      leaf || "image",
      contentData.contentType || /^data:([^;,]*)/i.exec(mediaURL)?.[1] || "",
      Ci.nsIMIMEService.VALIDATE_DEFAULT
    )
  );
  file.createUnique(Ci.nsIFile.NORMAL_FILE_TYPE, 0o600);
  if (isPrivate) {
    lazy.temporaryFiles.deleteTemporaryPrivateFileWhenPossible(file);
  } else {
    lazy.temporaryFiles.deleteTemporaryFileOnExit(file);
  }

  const saving = Cc["@mozilla.org/embedding/browser/nsWebBrowserPersist;1"].createInstance(
    Ci.nsIWebBrowserPersist
  );
  saving.persistFlags = Ci.nsIWebBrowserPersist.PERSIST_FLAGS_FROM_CACHE;
  await new Promise((resolve, reject) => {
    saving.progressListener = {
      QueryInterface: ChromeUtils.generateQI(["nsIWebProgressListener"]),
      onStateChange(_progress, _request, flags, status) {
        if (flags & Ci.nsIWebProgressListener.STATE_STOP) {
          if (Components.isSuccessCode(status)) {
            resolve();
          } else {
            reject(new Error("The image couldn't be downloaded"));
          }
        }
      },
      onProgressChange() {},
      onLocationChange() {},
      onStatusChange() {},
      onSecurityChange() {},
      onContentBlockingEvent() {},
    };
    saving.saveURI(
      uri,
      principal,
      0,
      contentData.referrerInfo,
      contentData.cookieJarSettings,
      null,
      null,
      file,
      Ci.nsIContentPolicy.TYPE_IMAGE,
      isPrivate
    );
  });
  return { urls: [Services.io.newFileURI(file).spec] };
}

// What the menu was opened on: the item's words, and how to get what it sends
function thingsUnder(menu) {
  const things = [];
  if (menu.onLink && isWebAddress(menu.linkURL)) {
    const { linkURL } = menu;
    things.push({ name: "Link", content: () => ({ urls: [withoutTrackers(linkURL)] }) });
  }
  if (menu.onImage && /^(https?|data):/i.test(menu.mediaURL)) {
    things.push({ name: "Image", content: () => savedImage(menu) });
  }
  if (menu.isTextSelected && !things.length) {
    const text = menu.selectionInfo.fullText;
    things.push({ name: "Selected Text", content: () => ({ text }) });
  }
  const page = menu.browser.currentURI.spec;
  if (!things.length && !menu.onEditable && isWebAddress(page)) {
    things.push({ name: "Page", content: () => ({ urls: [withoutTrackers(page)] }) });
  }
  return things;
}

async function send(window, thing, device) {
  try {
    await run("link.send", { key: device.key, ...(await thing.content()) });
  } catch (error) {
    console.error(error);
    const alert = Cc["@mozilla.org/alert-notification;1"].createInstance(
      Ci.nsIAlertNotification
    );
    alert.initWithObject({
      title: `Couldn't send to ${device.name}`,
      text: error.message,
    });
    lazy.alerts.showAlert(alert);
    return;
  }
  if (!window.closed) {
    window.gZenUIManager.showToast("mars-sent", { l10nArgs: { device: device.name } });
  }
}

function itemFor(document, thing, devices) {
  const sender = (label, device) => {
    const item = document.createXULElement("menuitem");
    item.setAttribute("label", label);
    item.addEventListener("command", () => send(document.defaultView, thing, device));
    return item;
  };
  if (devices.length === 1) {
    const item = sender(`Send ${thing.name} to ${devices[0].name}`, devices[0]);
    item.classList.add("menuitem-iconic");
    item.setAttribute("image", ICON);
    return item;
  }
  const menu = document.createXULElement("menu");
  menu.classList.add("menu-iconic");
  menu.setAttribute("image", ICON);
  menu.setAttribute("label", `Send ${thing.name} to Device`);
  const list = document.createXULElement("menupopup");
  list.append(...devices.map(device => sender(device.name, device)));
  menu.append(list);
  return menu;
}

function removeItems(popup) {
  for (const item of popup.querySelectorAll(`.${ITEM_CLASS}`)) {
    item.remove();
  }
}

function showItems(event) {
  const popup = event.currentTarget;
  if (event.target !== popup) {
    return;
  }
  removeItems(popup);
  const { ownerDocument: document } = popup;
  const menu = document.defaultView.gContextMenu;
  const devices = linkedDevices();
  if (!menu?.shouldDisplay || !devices.length) {
    return;
  }
  const items = thingsUnder(menu).map(thing => itemFor(document, thing, devices));
  if (!items.length) {
    return;
  }
  const line = document.createXULElement("menuseparator");
  for (const item of [line, ...items]) {
    item.classList.add(ITEM_CLASS);
  }
  popup.append(line, ...items);
}

export function start(undo) {
  follow("link");
  undo(leave);
  L10nRegistry.getInstance().registerSources([
    new L10nFileSource(WORDS, "app", ["en-US"], "resource://mars/localization/{locale}/"),
  ]);
  undo(() => L10nRegistry.getInstance().removeSources([WORDS]));
  undo(
    inEveryWindow(
      window => {
        window.document.l10n.addResourceIds(["mars.ftl"]);
        window.document.getElementById(MENU).addEventListener("popupshowing", showItems);
      },
      window => {
        const popup = window.document.getElementById(MENU);
        if (popup) {
          popup.removeEventListener("popupshowing", showItems);
          removeItems(popup);
        }
        window.document.l10n.removeResourceIds(["mars.ftl"]);
      }
    )
  );
}
