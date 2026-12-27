// A connection to a program on this computer over a Unix socket, text both ways.

const { NetUtil } = ChromeUtils.importESModule("resource://gre/modules/NetUtil.sys.mjs");

const transports = Cc["@mozilla.org/network/socket-transport-service;1"].getService(
  Ci.nsISocketTransportService
);

export function runtimeFile(...names) {
  const file = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
  file.initWithPath(Services.env.get("XDG_RUNTIME_DIR"));
  for (const name of names) {
    file.append(name);
  }
  return file;
}

export class UnixSocket {
  #input;
  #output;
  #decoder = new TextDecoder();
  #heard;
  #closed;
  #unsent = "";
  #open = true;

  // heard(text) with each piece as it arrives; closed() once, however the connection ends
  constructor(file, { heard = () => {}, closed = () => {} } = {}) {
    this.#heard = heard;
    this.#closed = closed;
    const transport = transports.createUnixDomainTransport(file);
    this.#output = transport.openOutputStream(0, 0, 0).QueryInterface(Ci.nsIAsyncOutputStream);
    this.#input = transport.openInputStream(0, 0, 0).QueryInterface(Ci.nsIAsyncInputStream);
    this.#listen();
  }

  get isOpen() {
    return this.#open;
  }

  // Never waits: what doesn't fit now is written when there is room.
  send(text) {
    const bytes = new TextEncoder().encode(text);
    this.#unsent += Array.from(bytes, byte => String.fromCharCode(byte)).join("");
    this.#write();
  }

  close() {
    if (!this.#open) {
      return;
    }
    this.#open = false;
    this.#input.close();
    this.#output.close();
    this.#closed();
  }

  #write() {
    if (!this.#open || !this.#unsent) {
      return;
    }
    try {
      const written = this.#output.write(this.#unsent, this.#unsent.length);
      this.#unsent = this.#unsent.slice(written);
    } catch (error) {
      if (error.result !== Cr.NS_BASE_STREAM_WOULD_BLOCK) {
        this.close();
        return;
      }
    }
    if (this.#unsent) {
      this.#output.asyncWait(
        { onOutputStreamReady: () => this.#write() },
        0,
        0,
        Services.tm.mainThread
      );
    }
  }

  #listen() {
    this.#input.asyncWait(
      {
        onInputStreamReady: () => {
          try {
            const bytes = NetUtil.readInputStream(this.#input, this.#input.available());
            this.#heard(this.#decoder.decode(bytes, { stream: true }));
          } catch {
            this.close();
            return;
          }
          this.#listen();
        },
      },
      0,
      0,
      Services.tm.mainThread
    );
  }
}
