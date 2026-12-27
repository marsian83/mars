// The page's part of sending a video on (send-to-device.sys.mjs): the second its video is at.

export class MarsSendToDeviceChild extends JSWindowActorChild {
  receiveMessage({ name }) {
    const video = this.#video();
    if (name === "Pause") {
      video?.pause();
      return null;
    }
    return video && this.#hasOwnTime(video) ? Math.floor(video.currentTime) : null;
  }

  // The page's own video is the biggest: the others are previews
  #video() {
    const size = video => video.clientWidth * video.clientHeight;
    const [biggest] = [...this.document.querySelectorAll("video")]
      .filter(video => video.readyState > video.HAVE_NOTHING && size(video) > 0)
      .sort((one, other) => size(other) - size(one));
    return biggest;
  }

  // Not a live one, which is where everyone is, and not YouTube's while it shows an ad: the
  // second is the ad's
  #hasOwnTime(video) {
    return (
      Number.isFinite(video.duration) &&
      !video.closest(".ad-showing") &&
      !this.document.querySelector(".ytp-live")
    );
  }
}
