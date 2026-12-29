// The page's part of copying the words in an image (copy-image-text.sys.mjs): the image as a PPM
// file, which is its size and then its pixels, so nothing outside the page's process has to decode
// what a site sent.

const { ContentDOMReference } = ChromeUtils.importESModule(
  "resource://gre/modules/ContentDOMReference.sys.mjs"
);

const XHTML = "http://www.w3.org/1999/xhtml";
const MOST_PIXELS = 16_000_000;
const LONGEST_SIDE = 32_000;
// one made of shapes has no size of its own to read it at
const SHAPES_SCALE = 2;
const PAPER = "white";

export class MarsCopyImageTextChild extends JSWindowActorChild {
  receiveMessage({ data: identifier }) {
    const image = ContentDOMReference.resolve(identifier);
    if (!image?.isConnected) {
      throw new Error("The image is gone from the page");
    }
    const { HTMLImageElement, SVGImageElement } = this.contentWindow;
    if (![HTMLImageElement, SVGImageElement].some(kind => kind.isInstance(image))) {
      throw new Error("The page shows it in a way that can't be read");
    }
    return this.#asPpm(this.#drawn(image));
  }

  #size(image) {
    const shown = image.getBoundingClientRect();
    const { image: file } = image.getRequest(Ci.nsIImageLoadingContent.CURRENT_REQUEST) ?? {};
    if (!file) {
      throw new Error("It hasn't loaded");
    }
    if (file.type === Ci.imgIContainer.TYPE_VECTOR) {
      return { width: shown.width * SHAPES_SCALE, height: shown.height * SHAPES_SCALE };
    }
    // the page counts in its own pixels, of which a sharp image has several to each
    const width = image.naturalWidth || shown.width;
    const height = image.naturalHeight || shown.height;
    const sharpness = Math.max(file.width, file.height) / Math.max(width, height);
    return { width: width * sharpness, height: height * sharpness };
  }

  #drawn(image) {
    const { width, height } = this.#size(image);
    const fits = Math.min(
      1,
      Math.sqrt(MOST_PIXELS / (width * height)),
      LONGEST_SIDE / Math.max(width, height)
    );
    const canvas = this.document.createElementNS(XHTML, "canvas");
    canvas.width = Math.max(1, Math.round(width * fits));
    canvas.height = Math.max(1, Math.round(height * fits));
    const pen = canvas.getContext("2d", { willReadFrequently: true });
    pen.fillStyle = this.#behind(image);
    pen.fillRect(0, 0, canvas.width, canvas.height);
    pen.drawImage(image, 0, 0, canvas.width, canvas.height);
    return pen.getImageData(0, 0, canvas.width, canvas.height);
  }

  // The colour a see-through image stands on
  #behind(image) {
    for (let node = image; node?.nodeType === image.ELEMENT_NODE; node = node.flattenedTreeParentNode) {
      const { backgroundColor } = this.contentWindow.getComputedStyle(node);
      if (backgroundColor.startsWith("rgb(")) {
        return backgroundColor;
      }
    }
    return PAPER;
  }

  #asPpm({ data, width, height }) {
    const head = new TextEncoder().encode(`P6\n${width} ${height}\n255\n`);
    const file = new Uint8Array(head.length + width * height * 3);
    file.set(head);
    for (let from = 0, to = head.length; from < data.length; from += 4) {
      file[to++] = data[from];
      file[to++] = data[from + 1];
      file[to++] = data[from + 2];
    }
    return file;
  }
}
