// A screenshot of a whole page, also of what is further down. mars-core takes and tells of screenshots
// (its capture module). When one was of a page that goes on, it asks here for that page and offers the
// rest; the browser draws it. Items in the page's menu and in the browser's own ask core for the same,
// so that every screenshot ends up in one place, in one way.
//
// The page is drawn, not scrolled and put together: what sticks to the top of it is there once. A page
// that keeps still while a part of it scrolls, as mail and chats do, can only be had by scrolling that
// part, which someone sees; it is put back.

import { run } from "resource://mars/mars-core.sys.mjs";
import { isWebPage, pageClicked } from "resource://mars/menus.sys.mjs";
import { showNotice } from "resource://mars/notices.sys.mjs";
import { inEveryPage } from "resource://mars/pages.sys.mjs";
import { inEveryWindow } from "resource://mars/windows.sys.mjs";

const { BrowserWindowTracker } = ChromeUtils.importESModule(
  "resource:///modules/BrowserWindowTracker.sys.mjs"
);
const { PanelMultiView } = ChromeUtils.importESModule(
  "moz-src:///browser/components/customizableui/PanelMultiView.sys.mjs"
);

const PAGE_PART = "WholePage";
const LABEL = "Screenshot Full Page \u00b7 Mars";
const ITEM = "mars-whole-page";
const PAGE_MENU = "contentAreaContextMenu";
const AFTER_IN_PAGE_MENU = "context-take-screenshot";
const APP_MENU = "appMenu-popup";
const AFTER_IN_APP_MENU = "appMenu-save-file-button2";
// what one picture can be: a side, and all of it, in the screen's pixels
const LONGEST_SIDE = 32_766;
const MOST_PIXELS = 50_000_000;
// the browser draws no more than this at once
const PIECE = 1024;
// each piece is over the end of the one before: a piece can end in the middle of a pixel, and what is
// under it would show there as a line
const OVERLAP = 1;
const PAPER = "rgb(255, 255, 255)";
// before mars-core gives up on it
const LONGEST_MS = 50_000;
// as much of a title as mars-screenshot tells
const TITLE_LENGTH = 300;

const DrawingError = class extends Error {};

// the tab the page's menu was opened for
const asked = new WeakMap();
let isOn = false;

export class MarsWholePageParent extends JSWindowActorParent {}

const partIn = page => page.getActor(`Mars${PAGE_PART}`);

// A PDF is shown by a page of the browser's own, which draws each sheet only as it comes into view.
const canBeDrawn = browser =>
  isWebPage(browser?.currentURI) && browser.documentContentType !== "application/pdf";

// The page at a point of a window, which has several beside each other in a split view
function pageAt({ document, gBrowser }, point) {
  const [x, y] = (point ?? "").split(",").map(Number);
  const there = point ? document.elementFromPoint(x, y)?.closest(".browserStack") : null;
  return there?.querySelector("browser") ?? gBrowser.selectedBrowser;
}

// The number of the page there in the window with this title, when there is more of it than that. Of
// windows with one title it is the one used last.
export async function longPageIn(title, point) {
  if (!isOn) {
    return null;
  }
  const window = BrowserWindowTracker.orderedWindows.find(
    ({ document }) => document.title.slice(0, TITLE_LENGTH) === title
  );
  const browser = window && pageAt(window, point);
  if (!canBeDrawn(browser)) {
    return null;
  }
  const page = browser.browsingContext.currentWindowGlobal;
  return (await partIn(page).sendQuery("IsLong")) ? page.innerWindowId : null;
}

// The sizes come from the page's process, which a page can have taken over.
function checked(size) {
  const { width, height, sharpness, scroller } = size;
  const all = [width, height, sharpness, ...(scroller ? Object.values(scroller) : [])];
  const isRight =
    all.every(Number.isFinite) &&
    Math.min(width, height) >= 1 &&
    sharpness > 0.1 &&
    sharpness < 20 &&
    (!scroller || scroller.height > 100);
  if (!isRight) {
    throw new DrawingError("The page couldn't be drawn");
  }
  return size;
}

// As much of it as a picture holds, from its top.
function fitting({ width, height, sharpness }) {
  const most = Math.min(LONGEST_SIDE, MOST_PIXELS / (width * sharpness)) / sharpness;
  return Math.floor(Math.min(height, most));
}

async function drawn(page, size) {
  const { width, sharpness, scroller } = size;
  const height = fitting(size);
  const canvas = new OffscreenCanvas(Math.floor(width * sharpness), Math.floor(height * sharpness));
  const pen = canvas.getContext("2d");
  pen.fillStyle = PAPER;
  pen.fillRect(0, 0, canvas.width, canvas.height);
  const until = Date.now() + LONGEST_MS;
  const draw = async (rect, top) => {
    if (Date.now() > until) {
      throw new DrawingError("The page took too long to draw");
    }
    const piece = await page.drawSnapshot(rect, sharpness, PAPER, {
      resetScrollPosition: !scroller,
    });
    pen.drawImage(piece, 0, Math.floor(top * sharpness));
    piece.close();
  };
  if (!scroller) {
    for (let top = 0; top < height; top += PIECE - OVERLAP) {
      await draw(new DOMRect(0, top, width, Math.min(PIECE, height - top)), top);
    }
    return canvas;
  }
  const last = size.height - scroller.height;
  for (let top = 0; top < height; top += scroller.height - OVERLAP) {
    // the last step is a shorter one, over some of what is there already
    const wanted = Math.min(top, last);
    const at = await partIn(page).sendQuery("ScrollTo", wanted);
    if (Math.abs(at - wanted) > 1) {
      // a chat that got its older messages meanwhile: the pieces wouldn't be of one page
      throw new DrawingError("The page changed while it was drawn");
    }
    await draw(new DOMRect(scroller.left, scroller.top, width, scroller.height), at);
  }
  return canvas;
}

// Puts the page of that number in a file. isCut: it was longer than a picture can be. mars-core asks
// for one at a time.
export async function drawPage(number, address) {
  const page = WindowGlobalParent.getByInnerWindowId(number);
  if (!isOn || !page?.isCurrentGlobal) {
    return { ok: false, why: "The page was closed" };
  }
  let part = null;
  try {
    part = partIn(page);
    const size = checked(await part.sendQuery("GetReady"));
    const canvas = await drawn(page, size);
    const picture = await (await canvas.convertToBlob()).arrayBuffer();
    const { path } = Services.io.newURI(address).QueryInterface(Ci.nsIFileURL).file;
    await IOUtils.write(path, new Uint8Array(picture), { tmpPath: `${path}.part` });
    return { ok: true, isCut: fitting(size) < Math.floor(size.height) };
  } catch (error) {
    if (!(error instanceof DrawingError)) {
      console.error("Mars feature whole_page:", error);
    }
    return {
      ok: false,
      why: error instanceof DrawingError ? error.message : "The page couldn't be drawn",
    };
  } finally {
    // it went with its page when that did
    if (page.isCurrentGlobal) {
      part?.sendAsyncMessage("Done");
    }
  }
}

async function ask(tab) {
  try {
    await run("capture.whole_page", {
      browser: Services.appinfo.processID,
      page: tab.linkedBrowser.browsingContext.currentWindowGlobal.innerWindowId,
    });
  } catch (error) {
    showNotice({ title: "Couldn't take the screenshot", text: error.message });
  }
}

function showPageItem(event) {
  const popup = event.currentTarget;
  if (event.target === popup) {
    const tab = pageClicked(popup.documentGlobal);
    asked.set(popup, tab);
    popup.querySelector(`.${ITEM}`).hidden = !canBeDrawn(tab?.linkedBrowser);
  }
}

function showAppItem({ currentTarget }) {
  const { document, gBrowser } = currentTarget.documentGlobal;
  PanelMultiView.getViewNode(document, ITEM).disabled = !canBeDrawn(gBrowser.selectedBrowser);
}

function addItems({ document, gBrowser, PanelUI }) {
  const popup = document.getElementById(PAGE_MENU);
  const inPageMenu = document.createXULElement("menuitem");
  inPageMenu.className = ITEM;
  inPageMenu.setAttribute("label", LABEL);
  inPageMenu.addEventListener("command", () => ask(asked.get(popup)));
  document.getElementById(AFTER_IN_PAGE_MENU).after(inPageMenu);
  popup.addEventListener("popupshowing", showPageItem);

  const place = PanelMultiView.getViewNode(document, AFTER_IN_APP_MENU);
  const inAppMenu = document.createXULElement("toolbarbutton");
  inAppMenu.id = ITEM;
  inAppMenu.className = "subviewbutton";
  inAppMenu.setAttribute("label", LABEL);
  // as the items beside it have theirs, which an image attribute would draw smaller
  inAppMenu.style.listStyleImage = `url("chrome://browser/skin/zen-icons/screenshot.svg")`;
  inAppMenu.addEventListener("command", () => {
    PanelUI.hide();
    ask(gBrowser.selectedTab);
  });
  place.after(inAppMenu);
  document.getElementById(APP_MENU)?.addEventListener("popupshowing", showAppItem);
}

function removeItems({ document }) {
  const popup = document.getElementById(PAGE_MENU);
  popup?.removeEventListener("popupshowing", showPageItem);
  popup?.querySelector(`.${ITEM}`)?.remove();
  document.getElementById(APP_MENU)?.removeEventListener("popupshowing", showAppItem);
  PanelMultiView.getViewNode(document, ITEM)?.remove();
}

export function start(undo) {
  isOn = true;
  undo(() => {
    isOn = false;
  });
  undo(inEveryPage(PAGE_PART, "whole-page", []));
  undo(
    inEveryWindow(window => {
      // an app's window has neither the menu nor a place for it
      if (window.toolbar.visible) {
        addItems(window);
      }
    }, removeItems)
  );
}
