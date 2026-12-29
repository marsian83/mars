// Copy the words in an image, from the right-click menu. The browser has an item for it that shows
// only where the system can read pictures. Mars can (its Lens), so the item shows here too, in the
// person's language, and does this instead. The page's part (copy-image-text-page.sys.mjs) gives the
// picture as it is drawn, so one that needs a login to load is read too.

import { run } from "resource://mars/mars-core.sys.mjs";
import { showNotice } from "resource://mars/notices.sys.mjs";
import { inEveryPage } from "resource://mars/pages.sys.mjs";
import { hideToast, showToast } from "resource://mars/toasts.sys.mjs";
import { runtimeFile } from "resource://mars/unix-socket.sys.mjs";
import { inEveryWindow } from "resource://mars/windows.sys.mjs";

const { clearTimeout, setTimeout } = ChromeUtils.importESModule(
  "resource://gre/modules/Timer.sys.mjs"
);

const MENU = "contentAreaContextMenu";
const ITEM = "context-imagetext";
const PAGE_PART = "CopyImageText";
// a small picture is read sooner than anyone wonders
const SLOW_MS = 700;
const READING = "mars-reading-image";
const START_LENGTH = 60;

export class MarsCopyImageTextParent extends JSWindowActorParent {}

const isWebPage = frame => /^https?$/.test(frame?.currentWindowGlobal?.documentURI.scheme ?? "");

async function textIn(picture) {
  const file = runtimeFile("mars-browser", `picture-${Services.uuid.generateUUID().number.slice(1, -1)}.ppm`).path;
  try {
    await IOUtils.write(file, picture);
    return (await run("lens.read_picture", { path: file })).text;
  } finally {
    await IOUtils.remove(file, { ignoreAbsent: true });
  }
}

function startOf(text) {
  const line = text.replace(/\s+/g, " ");
  return line.length > START_LENGTH ? `${line.slice(0, START_LENGTH).trimEnd()}…` : line;
}

async function copyText({ window, frameBrowsingContext, targetIdentifier }) {
  const page = frameBrowsingContext.currentWindowGlobal;
  const slow = setTimeout(() => showToast(window, READING), SLOW_MS);
  try {
    const picture = await page.getActor(`Mars${PAGE_PART}`).sendQuery("Picture", targetIdentifier);
    const text = await textIn(picture);
    if (!text) {
      showToast(window, "mars-no-text");
      return;
    }
    // with the page it is from, so that what a private window copies stays out of histories
    Cc["@mozilla.org/widget/clipboardhelper;1"]
      .getService(Ci.nsIClipboardHelper)
      .copyString(text, page);
    showToast(window, "mars-text-copied", {
      descriptionId: "mars-text-copied-start",
      start: startOf(text),
    });
  } catch (error) {
    console.error(error);
    showNotice({ title: "Couldn't read the image", text: error.message });
  } finally {
    clearTimeout(slow);
    hideToast(window, READING);
  }
}

function showItem(event) {
  const popup = event.currentTarget;
  const menu = popup.documentGlobal.gContextMenu;
  if (event.target === popup && menu?.shouldDisplay) {
    popup.querySelector(`#${ITEM}`).hidden = !(menu.onImage && isWebPage(menu.frameBrowsingContext));
  }
}

function chosen(event) {
  if (event.target.id === ITEM) {
    // before the browser's own way hears of it
    event.stopPropagation();
    copyText(event.currentTarget.documentGlobal.gContextMenu);
  }
}

export function start(undo) {
  undo(inEveryPage(PAGE_PART, "copy-image-text", [], { allFrames: true }));
  undo(
    inEveryWindow(
      ({ document }) => {
        const popup = document.getElementById(MENU);
        popup.addEventListener("popupshowing", showItem);
        popup.addEventListener("command", chosen, true);
      },
      ({ document }) => {
        const popup = document.getElementById(MENU);
        popup?.removeEventListener("popupshowing", showItem);
        popup?.removeEventListener("command", chosen, true);
      }
    )
  );
}
