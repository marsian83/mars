// The browser as a client of mars-core, the program behind Mars's shell (its protocol:
// src/mars-shell/core/INTERFACE.md in the repo, 2). One connection for every feature, opened by
// the first that needs it and kept while a topic is followed: when core restarts the topics go
// empty until it is back.

import { UnixSocket, runtimeFile } from "resource://mars/unix-socket.sys.mjs";

const { clearTimeout, setTimeout } = ChromeUtils.importESModule(
  "resource://gre/modules/Timer.sys.mjs"
);

const PROTOCOL = 1;
const FIRST_RETRY_MS = 500;
const LAST_RETRY_MS = 60_000;

let connection = null;
let commands = 0;
let retry = 0;
let retryAfter = FIRST_RETRY_MS;
const waiting = new Map();
const topics = new Map();

// A JSON merge patch (RFC 7396): how core sends a change of a topic
function patched(value, patch) {
  if (patch === null || typeof patch !== "object" || Array.isArray(patch)) {
    return patch;
  }
  const whole = value && typeof value === "object" && !Array.isArray(value) ? { ...value } : {};
  for (const [key, change] of Object.entries(patch)) {
    if (change === null) {
      delete whole[key];
    } else {
      whole[key] = patched(whole[key], change);
    }
  }
  return whole;
}

function say(message) {
  connection.send(`${JSON.stringify(message)}\n`);
}

function answered(message) {
  const command = waiting.get(message.id);
  if (!command) {
    return;
  }
  waiting.delete(message.id);
  if (message.t === "ok") {
    command.resolve(message.data);
  } else {
    command.reject(new Error(message.msg));
  }
  closeUnused();
}

function closeUnused() {
  if (!topics.size && !waiting.size) {
    connection?.close();
  }
}

function heard(message) {
  switch (message.t) {
    case "welcome":
      retryAfter = FIRST_RETRY_MS;
      break;
    case "snap":
      topics.set(message.topic, message.data);
      break;
    case "set":
      topics.set(message.topic, patched(topics.get(message.topic), message.data));
      break;
    case "ok":
    case "err":
      answered(message);
      break;
  }
}

function connect() {
  if (connection) {
    return;
  }
  clearTimeout(retry);
  let unfinished = "";
  connection = new UnixSocket(runtimeFile("mars", "core.sock"), {
    heard(text) {
      const lines = (unfinished + text).split("\n");
      unfinished = lines.pop();
      for (const line of lines) {
        heard(JSON.parse(line));
      }
    },
    closed() {
      connection = null;
      for (const topic of topics.keys()) {
        topics.set(topic, null);
      }
      for (const command of waiting.values()) {
        command.reject(new Error("Mars isn't answering"));
      }
      waiting.clear();
      if (topics.size) {
        retry = setTimeout(connect, retryAfter);
        retryAfter = Math.min(retryAfter * 2, LAST_RETRY_MS);
      }
    },
  });
  say({
    t: "hello",
    proto: PROTOCOL,
    role: "ctl",
    build: "browser",
    pid: Services.appinfo.processID,
  });
  if (topics.size) {
    say({ t: "sub", topics: [...topics.keys()] });
  }
}

// The value a state topic has now: null until core has sent it, and while core is away.
export function follow(topic) {
  const isNew = !topics.has(topic);
  if (isNew) {
    topics.set(topic, null);
  }
  if (!connection) {
    connect();
  } else if (isNew) {
    say({ t: "sub", topics: [topic] });
  }
  return topics.get(topic);
}

// Runs a command. Rejects with the sentence core would show for what went wrong.
export function run(command, args) {
  connect();
  return new Promise((resolve, reject) => {
    const id = `b${++commands}`;
    waiting.set(id, { resolve, reject });
    say({ t: "cmd", id, do: command, args });
  });
}

// Follows nothing any more. A command that is under way still gets its answer.
export function leave() {
  topics.clear();
  clearTimeout(retry);
  closeUnused();
}
