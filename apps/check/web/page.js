// The page: takes a file, hands it to the worker, shows the answer. Every text that comes out of a file is written as text, never as markup.
const at = (id) => document.getElementById(id);
const views = ['give', 'wait', 'wrong', 'which', 'results'];
const show = (view) => { for (const one of views) at(one).hidden = one !== view; at(view).scrollIntoView({ block: 'nearest' }); };
const make = (tag, text, name) => { const node = document.createElement(tag); if (text != null) node.textContent = text; if (name) node.className = name; return node; };

let worker, count, waiting, words = {}, file, last;
function begin() {
  worker?.terminate(); [worker, count, waiting] = [new Worker(new URL('./worker.js', import.meta.url), { type: 'module' }), 0, new Map()];
  worker.onmessage = ({ data }) => { const wait = waiting.get(data.n); waiting.delete(data.n); if ('answer' in data) wait.ok(data.answer); else { if (data.broken) begin(); wait.no(data); } };
  worker.onerror = () => { const lost = [...waiting.values()]; begin(); for (const wait of lost) wait.no({ error: '', broken: true }); };
}
const ask = (what, more = {}, hand = []) => new Promise((ok, no) => { waiting.set(++count, { ok, no }); worker.postMessage({ n: count, ask: what, ...more }, hand); });
const say = (text) => words[text] ?? text;

function speak({ words: said, language }) {
  words = said; document.documentElement.lang = language; at('language').value = language;
  for (const node of document.querySelectorAll('[data-t]')) node.textContent = say(node.dataset.t);
  document.title = `${say('Check your schedule')} | Sam&Sain`;
}

async function check(bytes, project) {
  show('wait');
  // The worker gets a copy, so another project of the same file, or another language, needs no second drop.
  try { last = await ask('check', { bytes: bytes.slice(0), project }); } catch ({ error, broken }) {
    at('why').textContent = error || (broken ? 'hello@samandsain.com' : ''); show('wrong'); return;
  }
  if (last.choose) {
    at('projects').replaceChildren(...last.choose.map((one) => { const button = make('button'); button.type = 'button'; button.append(make('b', `${one.id}  ${one.name}`), make('span', one.activities)); button.onclick = () => check(bytes, one.id); return button; }));
    show('which'); return;
  }
  file.project = project; results(); show('results'); at('results').querySelector('h2').focus?.();
}

function results() {
  at('name').textContent = last.name || last.id; at('line').textContent = last.line; at('activities').textContent = last.activities; at('data-date').textContent = last.data_date; at('finish').textContent = last.finish ?? '-';
  at('unscheduled').hidden = !last.unscheduled; at('unscheduled').textContent = last.unscheduled ?? ''; at('footer').textContent = last.footer;
  const by = new Map(last.checks.map((one) => [one.number, one])); const first = last.first.slice(0, 3).map((n) => by.get(n));
  at('first-title').textContent = say(first.length ? 'Fix these first' : 'Nothing fails');
  at('first').replaceChildren(...first.map((one) => { const card = make('article'); const found = make('p'); found.append(make('span', [one.found, one.result].filter(Boolean).join(' · '), 'bad'), ` (${one.target})`); card.append(make('h3', one.name), found, make('p', one.fix)); return card; }));
  at('checks').replaceChildren(...last.checks.map((one) => {
    const row = make('tr'), name = make('td'); name.append(make('b', `${one.number}. ${one.name}`), make('small', one.why ?? one.what));
    if (one.state === 'fail') {
      const more = make('details'); more.append(make('summary', say('How to fix it')), make('p', one.means), make('p', one.fix));
      if (one.items.length) { const list = make('ul'); list.append(...one.items.map(([id, text, value]) => { const item = make('li'); item.append(make('b', id), make('span', text), make('span', value)); return item; })); more.append(list); }
      if (one.more) more.append(make('p', `+${one.more}. ${say('More are in the report.')}`));
      name.append(more);
    }
    const chip = make('td'); chip.append(make('span', one.state_text, `chip ${one.state}`));
    row.append(name, make('td', [one.found, one.result].filter(Boolean).join(' · ')), make('td', one.target), chip); return row;
  }));
}

async function take(given, name) { if (!given) return; file = { bytes: given, name }; await check(given); }
const pick = async (chosen) => chosen && take(await chosen.arrayBuffer(), chosen.name);

const report = async (format) => new Blob([await ask('report', { format })], { type: format === 'html' ? 'text/html' : 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet' });
async function save(format) {
  const link = make('a'); link.href = URL.createObjectURL(await report(format)); link.download = `${(last.id || 'schedule').replace(/[^\w.-]+/g, '-')} schedule check.${format}`; link.click(); setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}
async function print() {
  const frame = make('iframe'); frame.style.cssText = 'position:fixed;width:0;height:0;border:0'; frame.title = say('Print the Report'); frame.srcdoc = await (await report('html')).text();
  frame.onload = () => { frame.contentWindow.onafterprint = () => frame.remove(); frame.contentWindow.focus(); frame.contentWindow.print(); }; document.body.append(frame);
}

begin();
const started = ask('start', { locale: navigator.languages?.[0] ?? navigator.language ?? 'en' }).then((answer) => {
  at('language').replaceChildren(...answer.languages.map(([code, name]) => { const option = make('option', name); option.value = code; return option; })); speak(answer);
}).catch(() => {});
at('language').onchange = async ({ target }) => { speak(await ask('speak', { code: target.value })); if (last?.checks && !at('results').hidden) check(file.bytes, file.project); };
at('file').onchange = ({ target }) => { pick(target.files[0]); target.value = ''; };
at('example').onclick = async () => take(await (await fetch(new URL('./example.xer', import.meta.url))).arrayBuffer(), 'example.xer');
at('print').onclick = print; at('save').onclick = () => save('html'); at('excel').onclick = () => save('xlsx');
for (const button of document.querySelectorAll('[data-again]')) button.onclick = () => { show('give'); at('file').focus(); };
// A file may be dropped anywhere on the page, also over the results of the one before.
let over = 0; addEventListener('dragenter', (e) => { e.preventDefault(); over += 1; at('drop').classList.add('over'); }); addEventListener('dragleave', () => { over -= 1; if (over <= 0) at('drop').classList.remove('over'); });
addEventListener('dragover', (e) => e.preventDefault()); addEventListener('drop', async (e) => { e.preventDefault(); over = 0; at('drop').classList.remove('over'); await started; pick(e.dataTransfer.files[0]); });
