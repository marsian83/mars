// Send to a linked phone or tablet from the right-click menu: a link, an image, the selected text,
// or the page when there is none of those. With one device linked the item names it, with more it
// opens a list, with none it isn't there.
//
// On the page of a video there is one more: the page goes with the second the video is at, so it
// continues there, and it stops here. The page's part (send-to-device-page.sys.mjs) knows the second.

import { followDevices, linkedDevices, sendTo } from "resource://mars/devices.sys.mjs";
import { inEveryPage } from "resource://mars/pages.sys.mjs";
import { inEveryWindow } from "resource://mars/windows.sys.mjs";
import { isVideoPage, videoAt } from "resource://mars/features/video-links.sys.mjs";

const { PrivateBrowsingUtils } = ChromeUtils.importESModule(
  "resource://gre/modules/PrivateBrowsingUtils.sys.mjs"
);
const { XPCOMUtils } = ChromeUtils.importESModule("resource://gre/modules/XPCOMUtils.sys.mjs");

const lazy = {};
XPCOMUtils.defineLazyServiceGetters(lazy, {
  fileNames: ["@mozilla.org/mime;1", Ci.nsIMIMEService],
  temporaryFiles: [
    "@mozilla.org/uriloader/external-helper-app-service;1",
    Ci.nsPIExternalAppLauncher,
  ],
  trackers: ["@mozilla.org/url-query-string-stripper;1", Ci.nsIURLQueryStringStripper],
});

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

const ANSWER_MS = 1000;
const MENU = "contentAreaContextMenu";
const ITEM_CLASS = "mars-send-to-device";
const WORDS = "mars";
const ICON = "resource://mars/icons/mars-link.svg";

export class MarsSendToDeviceParent extends JSWindowActorParent {}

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

// Null when the page doesn't answer: it is gone, or too busy to.
async function askPage(browser, question) {
  try {
    const page = browser.browsingContext.currentWindowGlobal.getActor("MarsSendToDevice");
    return await Promise.race([
      page.sendQuery(question),
      new Promise(resolve => setTimeout(resolve, ANSWER_MS, null)),
    ]);
  } catch (error) {
    console.error(error);
    return null;
  }
}

// These sites go to the next video in the same page, so which one it is is read when it is sent.
const videoIn = browser => ({
  label: place => `Continue Video on ${place}`,
  content: async () => {
    const address = withoutTrackers(browser.currentURI.spec);
    return { urls: [videoAt(address, await askPage(browser, "Second"))] };
  },
  sent: () => askPage(browser, "Pause"),
});

const sending = (name, content) => ({ label: place => `Send ${name} to ${place}`, content });

// What the menu was opened on: the item's words, and how to get what it sends
function thingsUnder(menu) {
  const things = [];
  if (menu.onLink && isWebAddress(menu.linkURL)) {
    const { linkURL } = menu;
    things.push(sending("Link", () => ({ urls: [withoutTrackers(linkURL)] })));
  }
  if (menu.onImage && /^(https?|data):/i.test(menu.mediaURL)) {
    things.push(sending("Image", () => savedImage(menu)));
  }
  if (menu.isTextSelected && !things.length) {
    const text = menu.selectionInfo.fullText;
    things.push(sending("Selected Text", () => ({ text })));
  }
  const page = menu.browser.currentURI.spec;
  if (!things.length && !menu.onEditable && isWebAddress(page)) {
    if (isVideoPage(page)) {
      things.push(videoIn(menu.browser));
    }
    things.push(sending("Page", () => ({ urls: [withoutTrackers(page)] })));
  }
  return things;
}

async function send(window, thing, device) {
  if (!(await sendTo(device, thing.content))) {
    return;
  }
  thing.sent?.();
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
    const item = sender(thing.label(devices[0].name), devices[0]);
    item.classList.add("menuitem-iconic");
    item.setAttribute("image", ICON);
    return item;
  }
  const menu = document.createXULElement("menu");
  menu.classList.add("menu-iconic");
  menu.setAttribute("image", ICON);
  menu.setAttribute("label", thing.label("Device"));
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
  undo(followDevices());
  undo(inEveryPage("SendToDevice", "send-to-device", []));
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
