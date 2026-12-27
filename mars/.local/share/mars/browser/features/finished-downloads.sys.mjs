// A notification when a download is done: a click opens the file, and its buttons show it in Files
// or send it to a linked device. Not for one the browser opens by itself, and never for one of a
// private window.

import { followDevices, linkedDevices, sendTo } from "resource://mars/devices.sys.mjs";
import { showNotice } from "resource://mars/notices.sys.mjs";

const { Downloads } = ChromeUtils.importESModule("resource://gre/modules/Downloads.sys.mjs");

const SHOW = "show";
const SEND = "send:";
// a notification has room for these beside Show in Files
const MOST_DEVICES = 2;

async function act(download, name, devices) {
  const { path } = download.target;
  if (!(await IOUtils.exists(path))) {
    showNotice({
      title: "Couldn't find the file",
      text: `${PathUtils.filename(path)} was moved or deleted`,
    });
  } else if (name === SHOW) {
    await download.showContainingDirectory();
  } else if (name?.startsWith(SEND)) {
    const device = devices.find(({ key }) => key === name.slice(SEND.length));
    await sendTo(device, { urls: [PathUtils.toFileURI(path)] });
  } else {
    await download.launch();
  }
}

function tellOf(download) {
  const devices = linkedDevices().slice(0, MOST_DEVICES);
  showNotice(
    {
      title: "Download finished",
      text: PathUtils.filename(download.target.path),
      buttons: [
        { name: SHOW, title: "Show in Files" },
        ...devices.map(({ key, name }) => ({ name: SEND + key, title: `Send to ${name}` })),
      ],
    },
    name => act(download, name, devices).catch(console.error)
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
  undo(followDevices());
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
