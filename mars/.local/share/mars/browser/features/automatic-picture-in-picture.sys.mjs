// A video that plays with sound goes on in a player when it is out of sight: its tab was left, or
// its window is on another workspace, minimized or wholly covered. It goes back into the page when
// that is seen again. The browser can do this and ships with it off. Someone's own choice in the
// browser's settings counts more than this.
//
// The player it opens leaves the keyboard where it is, and none opens behind the lock screen or
// over a game or anything else in full screen: picture-in-picture.sys.mjs, which this needs
// (features.sys.mjs), sees to that.

const OUT_OF_SIGHT = ["enable-when-switching-tabs", "enable-when-occluded"].map(
  when => `media.videocontrols.picture-in-picture.${when}.enabled`
);

export function start(undo) {
  const shipped = Services.prefs.getDefaultBranch("");
  for (const pref of OUT_OF_SIGHT) {
    const before = shipped.getBoolPref(pref);
    shipped.setBoolPref(pref, true);
    undo(() => shipped.setBoolPref(pref, before));
  }
}
