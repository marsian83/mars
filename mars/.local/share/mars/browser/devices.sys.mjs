// The phones and tablets linked with Mars Link. mars-core knows them and sends to them, as for the
// Devices panel.

import { follow, latest, run } from "resource://mars/mars-core.sys.mjs";
import { showNotice } from "resource://mars/notices.sys.mjs";

// Gives back what stops it.
export const followDevices = () => follow("link");

export const linkedDevices = () =>
  (latest("link")?.devices ?? []).filter(device => device.link !== "");

// content: { urls } or { text }, or a function that gets it. Says why when it couldn't be sent.
export async function sendTo(device, content) {
  try {
    const things = typeof content === "function" ? await content() : content;
    await run("link.send", { key: device.key, ...things });
    return true;
  } catch (error) {
    console.error(error);
    showNotice({ title: `Couldn't send to ${device.name}`, text: error.message });
    return false;
  }
}
