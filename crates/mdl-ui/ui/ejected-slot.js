// The window's side of an ejected memory card slot. When no
// slot is free and one names no card, the core answers an install with its
// question ("Slot 2 has no card (it was ejected). Put the new roster card
// there?") and writes nothing. The window puts that question with Yes and No:
// Yes runs the same command again with `useEjectedSlot: true`, No leaves the
// slot empty and says the card was not installed.
"use strict";
const M09EjectedSlot = (() => {
  const QUESTION = /^Slot ([12]) has no card \(it was ejected\)\. Put the new roster card there\?$/;
  function slotOf(message) {
    const m = QUESTION.exec(String(message == null ? "" : message).trim());
    return m ? Number(m[1]) : null;
  }
  function leftSentence(slot) {
    return "Slot " + slot + " was left empty, so the new roster card was not installed.";
  }
  // `call(args)` runs the command; `ask(question)` resolves true on Yes.
  // Resolves to { value } from the command, or { left } on No.
  async function answer(call, args, ask) {
    try {
      return { value: await call(args) };
    } catch (e) {
      const slot = slotOf(e && e.message !== undefined ? e.message : e);
      if (slot === null) throw e;
      if (await ask(String(e && e.message !== undefined ? e.message : e).trim())) {
        return { value: await call(Object.assign({}, args, { useEjectedSlot: true })) };
      }
      return { left: leftSentence(slot) };
    }
  }
  return { slotOf, leftSentence, answer };
})();
if (typeof module !== "undefined") module.exports = M09EjectedSlot;
