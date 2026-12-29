// Which fields of a page ask for a sign-in code, told as someone looking at the page would: by what
// the field says it is, by how it is drawn, and by what the page says around it. Never by how the
// page is built: every site and every library builds these another way. One field, a field for each
// letter, one unseen field under drawn boxes; with a longest length of one, of the whole code or none.

const TYPES = ["text", "tel", "number", "password"];
const NAMES_A_CODE =
  /\b(otp|otc|totp|2fa|mfa|two factor|second factor|one time|passcode|approvals code|(verification|verify|authentication|auth|login|sign in|confirmation|sms|email|access|\d digit) ?(code|token|pin))\b/;
const ASKS_FOR_ONE =
  /\b(otp|one time|passcode|verification|(\d digit|the|your|a|resend|enter|security) (code|pin))\b/;
const ANOTHER_CODE =
  /\b(zip|postal|post|country|area|dial|promo|coupon|discount|voucher|gift|referral|invite|tax|bank|sort|card|cvc|cvv|csc|qr)\b/;
const ANOTHER_KIND = /^(cc-|tel|postal|current-|new-|username|email)/;
const SHORTEST = 4;
const LONGEST = 8;
// a field drawn for one letter, in letters: room around it, and never room for a word
const WIDEST_BOX_EM = 6;
const SAME_PX = 2;
// how much of what is said before and after a field is about it
const LETTERS_BEFORE = 300;
const LETTERS_AFTER = 150;

const canBeFilled = field => !field.disabled && !field.readOnly && TYPES.includes(field.type);

// "loginOtp", "login-otp" and "Login OTP" are the same words
const plain = words =>
  words
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ");

function wordsOn(field) {
  const labels = [...(field.labels ?? [])].map(label => label.textContent);
  return plain([field.name, field.id, field.placeholder, field.ariaLabel, ...labels].join(" "));
}

// The fields drawn as one row of small boxes with this one, in the order they are read, or the
// field itself.
export function boxesOf(field) {
  const page = field.documentGlobal;
  const place = field.getBoundingClientRect();
  const letter = parseFloat(page.getComputedStyle(field).fontSize);
  if (place.width > letter * WIDEST_BOX_EM) {
    return [field];
  }
  const isBeside = other => {
    const { top, width, height } = other.getBoundingClientRect();
    return (
      Math.abs(top - place.top) < SAME_PX &&
      Math.abs(width - place.width) < SAME_PX &&
      Math.abs(height - place.height) < SAME_PX
    );
  };
  const row = [...field.getRootNode().querySelectorAll("input")].filter(
    other => canBeFilled(other) && isBeside(other)
  );
  return row.length >= SHORTEST && row.length <= LONGEST ? row : [field];
}

// What the page says from the field on, one way, up to the next field: from there it is about that
function saidFrom(field, boxes, way, most) {
  const { NodeFilter } = field.documentGlobal;
  const steps = field.ownerDocument.createTreeWalker(
    field.getRootNode(),
    NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT
  );
  steps.currentNode = field;
  let said = "";
  for (let node = steps[way](); node && said.length < most; node = steps[way]()) {
    if (node.nodeType === node.ELEMENT_NODE) {
      if (node.localName === "input" && canBeFilled(node) && !boxes.includes(node)) {
        break;
      }
    } else if (node.data.trim() && node.parentElement?.checkVisibility()) {
      said = way === "previousNode" ? `${node.data} ${said}` : `${said} ${node.data}`;
    }
  }
  return plain(said);
}

function isAskedAround(field, boxes) {
  return (
    ASKS_FOR_ONE.test(saidFrom(boxes[0], boxes, "previousNode", LETTERS_BEFORE)) ||
    ASKS_FOR_ONE.test(saidFrom(boxes.at(-1), boxes, "nextNode", LETTERS_AFTER))
  );
}

export function asksForCode(field) {
  const { HTMLInputElement } = field.documentGlobal;
  if (!HTMLInputElement.isInstance(field) || !canBeFilled(field)) {
    return false;
  }
  // the attribute as written: a browser that doesn't know a kind gives none back
  const kinds = (field.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/);
  if (kinds.includes("one-time-code")) {
    return true;
  }
  if (kinds.some(kind => ANOTHER_KIND.test(kind))) {
    return false;
  }
  const words = wordsOn(field);
  if (NAMES_A_CODE.test(words)) {
    return true;
  }
  if (ANOTHER_CODE.test(words)) {
    return false;
  }
  const boxes = boxesOf(field);
  if (boxes.length > 1) {
    return boxes.every(box => box.maxLength === 1) || isAskedAround(field, boxes);
  }
  const isShort = field.maxLength >= SHORTEST && field.maxLength <= LONGEST;
  const isForNumbers = field.inputMode === "numeric" || field.type === "number";
  return (isShort || isForNumbers) && (/\bcode\b/.test(words) || isAskedAround(field, boxes));
}
