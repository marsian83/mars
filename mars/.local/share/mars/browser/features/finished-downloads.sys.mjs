// A notification when a download is done, with buttons to open the file, when something can, and
// to show it in Files. Not for one the browser opens by itself, and never for one of a private
// window.

import { showNotice } from "resource://mars/notices.sys.mjs";

const { Downloads } = ChromeUtils.importESModule("resource://gre/modules/Downloads.sys.mjs");
const { DownloadIntegration } = ChromeUtils.importESModule(
  "resource://gre/modules/DownloadIntegration.sys.mjs"
);

const OPEN = "open";
const SHOW = "show";

// As the browser itself finds what opens a file: by its type and the last part of its name
function canOpen({ contentType, target }) {
  const [, ending = ""] = /\.([^.]+)$/.exec(PathUtils.filename(target.path)) ?? [];
  try {
    const kind = Cc["@mozilla.org/mime;1"]
      .getService(Ci.nsIMIMEService)
      .getFromTypeAndExtension(contentType, ending);
    return (
      kind.hasDefaultHandler || DownloadIntegration.shouldViewDownloadInternally(kind.type, ending)
    );
  } catch {
    // a kind of file nobody knows
    return false;
  }
}

async function act(download, name) {
  const { path } = download.target;
  if (!(await IOUtils.exists(path))) {
    showNotice({
      title: "Couldn't find the file",
      text: `${PathUtils.filename(path)} was moved or deleted`,
    });
  } else if (name === OPEN) {
    await download.launch();
  } else {
    await download.showContainingDirectory();
  }
}

function tellOf(download) {
  const opens = canOpen(download);
  const show = { name: SHOW, title: "Show in Files" };
  showNotice(
    {
      title: "Download finished",
      text: PathUtils.filename(download.target.path),
      buttons: opens ? [{ name: OPEN, title: "Open" }, show] : [show],
    },
    // a click on the words does what the first button does
    name => act(download, name ?? (opens ? OPEN : SHOW)).catch(console.error)
  );
}

class Watcher {
  // those that aren't done yet: the list also tells of the ones from before
  #running = new Set();
  // the browser forgets that it was to open a file as soon as it opens it
  #opened = new WeakSet();

  onDownloadAdded(download) {
    if (!download.succeeded) {
      this.#running.add(download);
      this.onDownloadChanged(download);
    }
  }

  onDownloadChanged(download) {
    if (download.launchWhenSucceeded) {
      this.#opened.add(download);
    }
    if (download.succeeded && this.#running.delete(download) && !this.#opened.has(download)) {
      tellOf(download);
    }
  }

  onDownloadRemoved(download) {
    this.#running.delete(download);
  }
}

export function start(undo) {
  const watcher = new Watcher();
  let isOn = true;
  undo(() => {
    isOn = false;
  });
  Downloads.getList(Downloads.PUBLIC)
    .then(async list => {
      if (isOn) {
        undo(() => list.removeView(watcher));
        await list.addView(watcher);
      }
    })
    .catch(console.error);
}
