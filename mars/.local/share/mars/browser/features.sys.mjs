// What Mars adds to Zen, one file per feature in features/. Each exports start(undo), which calls
// undo(step) with what takes back each thing it does as it does it. So a switch in Settings works
// in a running browser, and one that fails halfway leaves nothing behind.
//
// Zen only, as the mods and extensions are: another browser keeps its own ways. Each feature is
// loaded and started by itself: they lean on the browser's insides, which an update can change,
// and one that breaks must not take the others or the theme with it.
// One that failed isn't tried again until the browser starts again.
//
// The choices are ~/.config/mars/theme/browser-features.json, {name: on}, written by mars-theme
// from [browser.feature] in settings.toml. A feature it doesn't name is on. One that offers more
// than on and off has the choice's name there (scroll_to_top: where its button is, "none" as
// good as off), and exports choose(choice) for a change while it runs.

const FILES = {
  copy_image_text: "copy-image-text.sys.mjs",
  finished_downloads: "finished-downloads.sys.mjs",
  floating_pop_ups: "floating-pop-ups.sys.mjs",
  picture_in_picture: "picture-in-picture.sys.mjs",
  automatic_picture_in_picture: "automatic-picture-in-picture.sys.mjs",
  pull_to_reload: "pull-to-reload.sys.mjs",
  scroll_to_top: "scroll-to-top.sys.mjs",
  send_to_device: "send-to-device.sys.mjs",
  sign_in_codes: "sign-in-codes.sys.mjs",
  web_apps: "web-apps.sys.mjs",
  whole_page: "whole-page.sys.mjs",
};

// one that runs only with another, which is before it in FILES
const NEEDS = { automatic_picture_in_picture: "picture_in_picture" };

// the undo steps of each feature that runs, none for one that failed
const started = new Map();
const features = new Map();

function choicesIn(file) {
  try {
    return file.exists() ? JSON.parse(Cu.readUTF8File(file)) : {};
  } catch (error) {
    console.error(error);
    return {};
  }
}

function start(name, choice) {
  const steps = [];
  started.set(name, steps);
  try {
    const feature = ChromeUtils.importESModule(`resource://mars/features/${FILES[name]}`);
    feature.start(step => steps.push(step), choice);
    features.set(name, feature);
  } catch (error) {
    console.error(`Mars feature ${name} didn't start:`, error);
    takeBack(name);
  }
}

function takeBack(name) {
  features.delete(name);
  for (const step of started.get(name).splice(0).reverse()) {
    try {
      step();
    } catch (error) {
      console.error(`Mars feature ${name} left something behind:`, error);
    }
  }
}

const isWanted = choice => choice !== false && choice !== "none";

export function applyFeatureChoices(file) {
  const choices = choicesIn(file);
  for (const name of Object.keys(FILES)) {
    const choice = choices[name] ?? true;
    const wanted = isWanted(choice) && (!NEEDS[name] || features.has(NEEDS[name]));
    if (wanted && !started.has(name)) {
      start(name, choice);
    } else if (wanted) {
      features.get(name)?.choose?.(choice);
    } else if (started.has(name)) {
      takeBack(name);
      started.delete(name);
    }
  }
}
