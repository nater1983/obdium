// Bridge to the offline AI mechanic in the backend (backend/src/ai.rs).
// The model runs on this laptop through Ollama; answers arrive token by
// token so the user sees words as soon as they are written.

const { listen, emit } = window.__TAURI__.event;

let nextId = Date.now();
const pending = new Map();
const statusListeners = new Set();
let lastStatus = { state: "unknown", model: null, loaded: false, message: "" };

listen("local-ai-token", (e) => {
  pending.get(e.payload.id)?.onToken?.(e.payload.text);
});

listen("local-ai-done", (e) => {
  const p = pending.get(e.payload.id);
  if (!p) return;
  pending.delete(e.payload.id);
  p.onDone?.(e.payload);
});

listen("local-ai-status", (e) => {
  lastStatus = e.payload;
  statusListeners.forEach((fn) => fn(lastStatus));
});

/** Subscribe to engine status changes; called at once with the last one. */
export function onStatus(fn) {
  statusListeners.add(fn);
  fn(lastStatus);
  return () => statusListeners.delete(fn);
}

export function getStatus() {
  return lastStatus;
}

/** Ask the backend for the engine status, starting Ollama if `start`. */
export function refreshStatus(start = true) {
  emit("local-ai-get-status", { start });
}

/** Load the model into memory ahead of the first question. */
export function warmUp() {
  emit("local-ai-warmup");
}

/**
 * Ask the model. Only one answer runs at a time: a new question stops the
 * previous one (its onDone receives cancelled: true). `format` is an
 * optional JSON schema: the answer is then JSON matching it.
 * @returns {number} request id
 */
export function ask(messages, { maxTokens = 350, temperature = 0.3, format = null, onToken, onDone } = {}) {
  const id = ++nextId;
  pending.set(id, { onToken, onDone });
  emit("local-ai-ask", { id, messages, max_tokens: maxTokens, temperature, format });
  return id;
}

export function cancel() {
  emit("local-ai-cancel");
}

export function isBusy() {
  return pending.size > 0;
}
