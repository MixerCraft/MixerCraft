"use strict";
/**
 * Reads what Discord sends. Each message is a frame: a number saying what kind it is, the length of
 * the text, then the text as JSON. Frames arrive as they come: several together, or one in pieces.
 *
 * `discord-rpc` keeps only the first of the frames that arrive together, so announcements were lost
 * when Discord had a lot to say, such as several people starting and stopping speaking.
 */

const HEADER = 8;

/** A function to give each piece of data to. `onFrame(kind, message)` hears every complete frame. */
function reader(onFrame) {
  let waiting = Buffer.alloc(0);
  return (chunk) => {
    waiting = Buffer.concat([waiting, chunk]);
    while (waiting.length >= HEADER) {
      const end = HEADER + waiting.readUInt32LE(4);
      if (waiting.length < end) return; // the rest is still on its way
      const kind = waiting.readUInt32LE(0);
      const text = waiting.toString("utf8", HEADER, end);
      waiting = waiting.subarray(end);
      let message;
      try {
        message = JSON.parse(text);
      } catch {
        continue; // one bad message must not stop the ones after it
      }
      onFrame(kind, message);
    }
  };
}

const PING = 3, PONG = 4, FRAME = 1, CLOSE = 2;

/** Have `discord-rpc`'s local connection read with the reader above. */
function mend(Transport) {
  const connect = Transport.prototype.connect;
  if (Transport.mended) return;
  Transport.mended = true;
  Transport.prototype.connect = async function () {
    await connect.call(this);
    // Nothing has been read yet: the connection has only just been asked for.
    this.socket.removeAllListeners("readable");
    const read = reader((kind, message) => {
      if (kind === PING) this.send(message, PONG);
      else if (kind === CLOSE) this.emit("close", message);
      else if (kind === FRAME && message) this.emit("message", message);
    });
    this.socket.on("data", read);
    this.socket.resume();
  };
}

module.exports = { reader, mend };
