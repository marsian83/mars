// The page's part of picture-in-picture (picture-in-picture.sys.mjs): the picture a page shows
// for a video that hasn't played yet. That is the video's poster, or a picture laid over the
// whole of it. It goes to the browser as pixels, so that no file from the web is opened there.

const { ContentDOMReference } = ChromeUtils.importESModule(
  "resource://gre/modules/ContentDOMReference.sys.mjs"
);

const WIDEST_PX = 960;
// a picture over less of the video than this is a button or a badge
const WHOLE = 0.8;

export class MarsPictureInPictureChild extends JSWindowActorChild {
  receiveMessage({ data: videoRef }) {
    const video = ContentDOMReference.resolve(videoRef);
    return video?.played.length === 0 ? this.#pictureOf(video) : null;
  }

  async #pictureOf(video) {
    const address = video.poster || this.#pictureOver(video);
    const box = video.getBoundingClientRect();
    if (!address || !box.width || !box.height) {
      return null;
    }
    const image = new this.contentWindow.Image();
    image.src = address;
    await image.decode();
    const width = Math.round(Math.min(box.width, WIDEST_PX));
    const height = Math.max(1, Math.round((width * box.height) / box.width));
    const canvas = this.document.createElement("canvas");
    Object.assign(canvas, { width, height });
    const drawing = canvas.getContext("2d");
    // it fills the video as the page's own does, cut at the sides that are too long
    const scale = Math.max(width / image.naturalWidth, height / image.naturalHeight);
    const [wide, high] = [image.naturalWidth * scale, image.naturalHeight * scale];
    drawing.drawImage(image, (width - wide) / 2, (height - high) / 2, wide, high);
    const { data } = drawing.getImageData(0, 0, width, height);
    return { width, height, pixels: new Uint8ClampedArray(data).buffer };
  }

  #pictureOver(video) {
    const box = video.getBoundingClientRect();
    const middle = [box.x + box.width / 2, box.y + box.height / 2];
    for (const element of this.document.elementsFromPoint(...middle)) {
      const own = element.getBoundingClientRect();
      if (own.width < box.width * WHOLE || own.height < box.height * WHOLE) {
        continue;
      }
      const background = this.contentWindow.getComputedStyle(element).backgroundImage;
      const address = element.currentSrc || /^url\("(.+?)"\)/.exec(background)?.[1];
      if (address && element !== video) {
        return address;
      }
      if (element === video) {
        break;
      }
    }
    return null;
  }
}
