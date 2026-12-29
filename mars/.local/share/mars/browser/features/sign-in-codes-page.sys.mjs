// The page's part of sign-in codes (sign-in-codes.sys.mjs): whether the field with the keyboard asks
// for a code, where it is, and filling it in.

const TYPES = ["text", "tel", "number", "password"];
// what a site calls a field for a code. "Security code" isn't here: most are a card's.
const NAMES_A_CODE =
  /\b(otp|otc|totp|2fa|mfa|two factor|one time|passcode|(verification|verify|authentication|auth|login|sign in|confirmation|sms|email|access|\d digit) ?(code|token|pin))\b/;
const ANOTHER_CODE =
  /\b(zip|postal|post|country|area|dial|promo|coupon|discount|voucher|gift|referral|invite|tax|bank|sort|card|cvc|cvv|csc|qr)\b/;
const SHORTEST = 4;
const LONGEST = 8;
// how far up the page the boxes of one code have their common parent
const BOXES_WITHIN = 4;
const WHILE_ASKING = ["scroll", "resize", "input", "keydown", "pagehide"];
// a field smaller than this isn't one anybody sees
const SMALLEST_PX = 8;

const isOneLetter = field => field.maxLength === 1;
const canBeFilled = field => !field.disabled && !field.readOnly && TYPES.includes(field.type);

// The boxes of a code that has one for each letter, or the field itself
function boxesOf(field) {
  if (!isOneLetter(field)) {
    return [field];
  }
  let around = field.parentElement;
  for (let up = 0; around && up < BOXES_WITHIN; up++, around = around.parentElement) {
    const boxes = [...around.querySelectorAll("input")].filter(
      box => isOneLetter(box) && canBeFilled(box)
    );
    if (boxes.length >= SHORTEST) {
      return boxes.length <= LONGEST ? boxes : [field];
    }
  }
  return [field];
}

// "loginOtp", "login-otp" and "Login OTP" are the same words
function wordsOn(field) {
  const labels = [...(field.labels ?? [])].map(label => label.textContent);
  return [field.name, field.id, field.placeholder, field.ariaLabel, ...labels]
    .join(" ")
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ");
}

function asksForCode(field) {
  const { HTMLInputElement } = field.documentGlobal;
  if (!HTMLInputElement.isInstance(field) || !canBeFilled(field)) {
    return false;
  }
  // the attribute as written: a browser that doesn't know a kind gives none back
  const kinds = (field.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/);
  if (kinds.includes("one-time-code")) {
    return true;
  }
  if (kinds.some(kind => /^(cc-|tel|postal|current-|new-|username|email)/.test(kind))) {
    return false;
  }
  const words = wordsOn(field);
  const hasRoomForOne = field.maxLength >= SHORTEST && field.maxLength <= LONGEST;
  return (
    NAMES_A_CODE.test(words) ||
    boxesOf(field).length > 1 ||
    (/\bcode\b/.test(words) &&
      !ANOTHER_CODE.test(words) &&
      (hasRoomForOne || field.inputMode === "numeric"))
  );
}

export class MarsSignInCodesChild extends JSWindowActorChild {
  #field = null;
  #isTold = false;
  // ends the listening
  #asked = null;

  handleEvent({ type, composedTarget, relatedTarget, key }) {
    switch (type) {
      case "focusin":
        this.#entered(composedTarget);
        break;
      case "focusout":
        // from one box of a code to the next it stays
        if (this.#field && !(relatedTarget && boxesOf(this.#field).includes(relatedTarget))) {
          this.#leave();
        }
        break;
      case "keydown":
        if (key === "Escape") {
          this.#leave();
        }
        break;
      case "pagehide":
        this.#leave();
        break;
      default:
        this.#changed();
    }
  }

  receiveMessage({ name, data }) {
    if (name === "Where") {
      return this.#where();
    }
    return this.#fill(data);
  }

  didDestroy() {
    this.#stopListening();
  }

  #entered(field) {
    if (!asksForCode(field)) {
      return;
    }
    if (!this.#field) {
      this.#listen();
      this.sendAsyncMessage("Asks");
    }
    this.#field = field;
  }

  #leave() {
    if (!this.#field) {
      return;
    }
    this.#stopListening();
    this.sendAsyncMessage("Leaves");
  }

  #listen() {
    const { contentWindow: page, document } = this;
    this.#asked = new AbortController();
    const { signal } = this.#asked;
    for (const type of WHILE_ASKING) {
      page.addEventListener(type, this, {
        mozSystemGroup: true,
        capture: true,
        passive: true,
        signal,
      });
    }
    // a field taken out of the page doesn't say that it loses the keyboard
    const changes = new page.MutationObserver(() => {
      if (this.#field?.isConnected) {
        this.#changed();
      } else {
        this.#leave();
      }
    });
    changes.observe(document, { childList: true, subtree: true });
    signal.addEventListener("abort", () => changes.disconnect(), { once: true });
  }

  #stopListening() {
    this.#field = null;
    this.#asked?.abort();
    this.#asked = null;
  }

  // Told once per picture the page draws, however fast it scrolls
  #changed() {
    if (this.#isTold) {
      return;
    }
    this.#isTold = true;
    this.contentWindow.requestAnimationFrame(() => {
      this.#isTold = false;
      if (this.#field) {
        this.sendAsyncMessage("Changed");
      }
    });
  }

  // On the screen, as a frame in the page doesn't know where it is in it. Nowhere once something
  // is typed, or while nobody can see it.
  #where() {
    if (!this.#field?.isConnected) {
      return null;
    }
    const boxes = boxesOf(this.#field);
    if (boxes.some(box => box.value)) {
      return null;
    }
    const { left, top, width, height } =
      this.contentWindow.windowUtils.getElementBoundingScreenRect(boxes[0]);
    const isSeen =
      boxes[0].checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
      Math.min(width, height) >= SMALLEST_PX;
    return isSeen ? { left, top, width, height } : null;
  }

  // As if typed, so the site takes notice. False when the field has gone.
  #fill(code) {
    if (!this.#field?.isConnected) {
      return false;
    }
    const boxes = boxesOf(this.#field);
    if (boxes.length === 1) {
      boxes[0].setUserInput(code);
      return true;
    }
    for (const [at, box] of boxes.entries()) {
      box.setUserInput(code[at] ?? "");
    }
    return true;
  }
}
