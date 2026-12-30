// As wasm-bindgen writes it: a module that imports its snippets and loads the wasm next to it.
import { hello } from "./snippets/x/background.js";
export default async function init() {
  const { instance } = await WebAssembly.instantiateStreaming(fetch(new URL("app_bg.wasm", import.meta.url)), {});
  return hello(instance.exports.answer());
}
