// The check runs here, beside the page, so the page stays usable while a large file is read. It answers {ask, ...} messages one by one.
// Nothing here or in the program sends anything: the only addresses asked for are the program itself and one language file.
import init, { check, language_for, languages, report, speak } from './sam-check.js';

const ready = init({ module_or_path: new URL('./sam-check_bg.wasm', import.meta.url) });
let spoken = 'en';
const known = new Set(['en']);

async function say(code) {
  let text;
  if (!known.has(code)) {
    const answer = await fetch(new URL(`./lang/${code}.txt`, import.meta.url));
    if (!answer.ok) return speak((spoken = 'en'));
    text = await answer.text(); known.add(code);
  }
  spoken = code;
  return speak(code, text);
}

const answers = {
  async start({ locale }) { const code = language_for(locale); return { languages: JSON.parse(languages()), words: JSON.parse(await say(code)), language: spoken }; },
  async speak({ code }) { return { words: JSON.parse(await say(code)), language: spoken }; },
  check: ({ bytes, project }) => JSON.parse(check(new Uint8Array(bytes), project)),
  report: ({ format }) => report(format),
};

self.onmessage = async ({ data: { n, ask, ...what } }) => {
  try { await ready; postMessage({ n, answer: await answers[ask](what) }); }
  // A stop of the program itself (not an answer in words) leaves it unusable: the page starts a new worker.
  catch (error) { postMessage({ n, error: typeof error === 'string' ? error : '', broken: typeof error !== 'string' }); }
};
