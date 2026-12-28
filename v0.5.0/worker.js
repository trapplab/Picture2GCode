import init, { handle } from "./picture2gcode.js";

const ready = init();

// Set right away: messages that arrive before there is a handler would be lost.
onmessage = async (message) => {
  try {
    await ready;
    handle(message.data);
  } catch (error) {
    // Errors in async functions do not reach the page on their own.
    reportError(error);
  }
};
