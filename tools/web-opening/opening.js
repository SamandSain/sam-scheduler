// Counts the program in as it arrives, and hands it over ready to start. The first visit fetches it; the browser keeps it for the next ones.
const at = (id) => document.getElementById(id), TOTAL = __TOTAL__, SENT = __SENT__;
const show = (part, text) => { const bar = at('op_bar'); if (!bar) return; bar.firstElementChild.style.width = `${Math.max(2, part * 100)}%`; bar.setAttribute('aria-valuenow', Math.round(part * 100)); at('op_say').textContent = text; };
async function count(answer) {
  // How much comes over the line: the compressed file, or on a plain http address the whole of it.
  const coded = answer.headers.get('content-encoding'), whole = coded === 'br' ? SENT : coded ? 0 : TOTAL, from = performance.now(), read = answer.body.getReader(); let got = 0;
  for (;;) {
    const { done, value } = await read.read(); if (done) return; got += value.length;
    const part = Math.min(1, got / TOTAL), gone = (performance.now() - from) / 1000, left = gone * (1 - part) / part;
    // What the browser has kept is there at once: nothing to count then.
    if (gone < .4) continue;
    show(part * .95, whole ? `${Math.round(part * 100)}% of ${Math.round(whole / 1e6)} MB` : `${Math.round(part * 100)}%`);
    const say = at('op_left'); if (say) say.textContent = got > TOTAL / 20 && left >= 2 ? `about ${Math.round(left)} seconds left` : '';
  }
}
async function bring(url) {
  // The browser compiles the answer itself, so it can keep what it compiled; a copy is counted.
  const answer = await fetch(url), copy = answer.body ? answer.clone() : null; if (copy) count(copy).catch(() => {});
  let program; try { program = await WebAssembly.compileStreaming(answer); } catch { program = await WebAssembly.compile(await (await fetch(url)).arrayBuffer()); }
  show(.99, 'Opening…'); const left = at('op_left'); if (left) left.textContent = ''; return program;
}
window.samProgram = bring('__URL__');
