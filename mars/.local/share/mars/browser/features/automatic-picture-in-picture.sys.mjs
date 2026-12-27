// A video that plays with sound goes on in a player when its tab is left, and back into the page
// when the tab is shown again. The browser can do this and ships with it off. Someone's own
// choice in the browser's settings counts more than this.
//
// The player it opens leaves the keyboard where it is: picture-in-picture.sys.mjs, which this
// needs (features.sys.mjs), sees to that.

const WHEN_LEAVING_TAB =
  "media.videocontrols.picture-in-picture.enable-when-switching-tabs.enabled";

export function start(undo) {
  const shipped = Services.prefs.getDefaultBranch("");
  const before = shipped.getBoolPref(WHEN_LEAVING_TAB);
  shipped.setBoolPref(WHEN_LEAVING_TAB, true);
  undo(() => shipped.setBoolPref(WHEN_LEAVING_TAB, before));
}
