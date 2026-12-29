// What to call a page's site to a person.

// The part of its address nobody else can have, as the address bar writes it: a long one begins with
// whatever its owner likes.
export function siteName(address) {
  try {
    return Services.io.newURI(`https://${Services.eTLD.getBaseDomain(address)}`).displayHost;
  } catch {
    // a number, or a name without an ending
    return address.displayHost;
  }
}
