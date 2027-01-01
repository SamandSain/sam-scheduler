"""SAM's texts and their translations (the crate crates/lang; a language is crates/lang/lang/<code>.txt).

  python tools/lang.py texts [screen|messages|files]        every text SAM can show, one a line
  python tools/lang.py missing <code> [screen|messages|files]   those the language has no words for yet
  python tools/lang.py parts <folder> <words> [screen|messages|files]   the same texts as numbered files NN.txt of about so many words
  python tools/lang.py join <code> <folder>           takes the translated parts <folder>/<code>/NN.txt of the numbered ones in <folder>/parts
  python tools/lang.py add <code> <file>              takes "English<TAB>translation" lines into the language's file
  python tools/lang.py check [<code>]                 places, access letters, line breaks and leftovers; exit 1 on a fault
  python tools/lang.py unseen <asked> <dump.json>...  texts of a screen dump that never went through the lookup

A new line in a text is written \\n. A place ({name}, {:.1}) is written {}; a translation may number them ({1} before {0})."""
import collections, glob, json, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rust_strings import literals, phrase
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); LANG = os.path.join(ROOT, 'crates', 'lang', 'lang')
PARTS = {'screen': ('apps/desktop/src', 'crates/ui-kit/src', 'apps/cloud/src', 'apps/check/src'), 'messages': ('crates/commands/src', 'crates/domain/src', 'crates/engine/src', 'crates/lan-client/src', 'apps/server/src'), 'files': ('crates/exchange/src', 'crates/storage/src')}
SHOWN = ('tr', 'trs', 'told', 'word', 'lang::tr', 'lang::trs', 'lang::told', 'lang::word')
# Never on the screen: a stop of the program, a log line, a name for the debugger, a query.
HIDDEN = re.compile(r'expect|assert|panic|unreachable|debug_|log::|\.eq_ignore|strip_prefix|starts_with|ends_with|\.contains|\.execute|\.query|\.prepare|Digest|\.join$|env!|todo')
NAMES = {'fa': 'فارسی', 'fr': 'Français', 'es': 'Español', 'pt-BR': 'Português (Brasil)', 'de': 'Deutsch', 'it': 'Italiano', 'tr': 'Türkçe', 'nl': 'Nederlands', 'pl': 'Polski', 'ro': 'Română', 'cs': 'Čeština', 'sv': 'Svenska', 'no': 'Norsk', 'da': 'Dansk', 'fi': 'Suomi', 'hu': 'Magyar', 'el': 'Ελληνικά', 'uk': 'Українська', 'ru': 'Русский', 'id': 'Bahasa Indonesia', 'vi': 'Tiếng Việt', 'zh-CN': '简体中文', 'zh-TW': '繁體中文', 'ja': '日本語', 'ko': '한국어', 'ar': 'العربية'}
# Names, and the languages' own names.
KEEP = {'SAM', 'SAM Scheduler', 'Sam&Sain', 'English', 'Windows', 'Linux', 'macOS', 'Mac', 'Excel', 'GitHub', 'Microsoft Sans Serif', 'MS Sans Serif', 'Segoe UI', 'Arial', 'Calibri', 'Verdana', 'Tahoma', 'User Shell Folders', 'Shell Folders', 'Times New Roman', 'Courier New', 'Hack', 'Ubuntu'}

# lang::dated puts these into the dates of the time scale and the calendars.
DATES = 'January February March April May June July August September October November December Jan Feb Mar Apr Jun Jul Aug Sep Oct Nov Dec Monday Tuesday Wednesday Thursday Friday Saturday Sunday Mon Tue Wed Thu Fri Sat Sun'.split()

# The small words that SAM's sentences put beside a number or a name (lang.rs, sentence).
WORDS = 'activity|activities|relationship|relationships|item|items|check|checks|rule|rules|day|days|hour|hours|minute|minutes|week|weeks|month|months|later|earlier|ascending|descending|start|finish|on|off|yes|no|none|active|inactive|activated|deactivated|can edit|can look at|can look at and comment on|edit|comment on|takes|take|has its|have their|its|their|date was|dates were|does|do|file|files|portrait|landscape|plus|minus|times|divided by|or|and|editor|viewer|checked out|opened exclusively|held exclusively|open exclusively|a shared record|a record|the shared project|the workspace|predecessor|successor|project|projects|resource|resources|row|rows|change|changes|the highest shift period|the highest dated|critical|not critical|unknown|to|working days|calendar days|predecessor and successor'.split('|')
WORDS += '''&Change
saved analyses: {}
submissions: {}
marked items: {}
{}: not summarized: {}
&Schedule
No.
Pred.
Succ.
Var.
Rem.
% complete
Half-step
by Activity ID
largest first
most negative first
longest lags first
grouped by type
needs a baseline
there is nothing of this kind in the project to count
no target is set in Check Schedule Parameters
the check could not be run
the project has not been scheduled since it last changed
no finish target
the path has no length
the project has no finish date
none set
target {}
under {}%
over {}%
all {}
not counted: {}
the finish moved {} of {} days
Go To selects the chosen one in Activities.
the longest path of the last Schedule
activities with no total float
the last submission ({})
the date you gave (that day included)
budgeted cost
budgeted hours
planned duration
the longest path
total float
retained logic
progress override
actual dates
start float
finish float
the smaller of start and finish float
SAM's recalculation
the file's own dates
working days of the window's calendar
Check Schedule Parameters
a constraint sets its date
it starts at the data date
the work before it is done
nothing before it sets its date
the project finish
day {} to day {}
day {} to day {} (critical)
by {} {} on {}
{} as it was
{} drives the project finish
{} drives {}
{} drives {} activities, as far as {}
{} drives nothing after it
the standard defaults
{}% or less
none allowed
{}% or more
the schedule carries no resources or costs
Project {} ({})
Baseline {} of {} (revision {})
Submission {} of {} (data date {})
{} of {} relationships
{} of {} relationships ({})
{} of {} relationships are finish-to-start ({})
{} of {} activities ({})
{} of {} days
{} activities
{} activity
{} relationships
{} relationship
{} updates
{} update
{} windows
{} window
{} day later
{} day earlier
{} days later
{} days earlier'''.split('\n')

def begins(literal):
    """A sentence that starts with a place, a number or a sign: "{} written to {}", "% Complete Type", "1 page"."""
    s = literal.strip('b"'); words = re.findall(r'(?<![\w{.:/_-])[A-Za-z][a-z]+(?![\w}:/_=(])', re.sub(r'\{[^{}]*\}', '{}', s))
    # A count with its one word: "1 duration", "{n} durations".
    if re.fullmatch(r'(1|\{[^{}]*\}) [a-z]{3,}', s): return True
    return bool(re.match(r'^(\{[^{}]*\}|%|#|\d)[ ,:(A-Z]', s)) and len(words) >= 2 and not re.search(r'[=<>\\|]|::|_|;(?! [a-z(])', s)

PART = re.compile(r'^(?:[;,.:|\u00b7]? +|\n(?=[A-Z]))+(?=[\w({])')

def part_of(literal):
    """A part that a message gets only when it applies, without what joins it: " Undo reverts it.", "; {} read-only skipped", " (primary role)".
    The program says each part by itself (crates/lang, in_parts). None for any other text."""
    s = text_of(literal); m = PART.match(s)
    if not m or re.search(r'[<>=\\\t]|::|_|\r|(?<!\w)[a-z]+\.[a-z]{2,4}\b|\b(SELECT|INSERT|UPDATE|DELETE|WHERE|FROM|AND|VALUES|JOIN)\b', re.sub(r'\{[^{}]*\}', '{}', s)): return None
    rest = s[m.end():].strip(); words = re.findall(r'[A-Za-z][a-z]+', re.sub(r'\{[^{}]*\}', ' ', rest))
    return rest if len(words) >= 2 and not rest.startswith('{}: ') else None

# What a refusal is handed over in. Its text may begin with a quotation mark, a place or a small letter ('"a30" is not a duration:...'), so the
# beginning says nothing about it there (31 Dec 2026: about a hundred of them stood in English in the middle of another language).
REFUSED = {'Err', 'bail!', 'anyhow!', '.ok_or', '.ok_or_else', '.map_err', '.report'}
# Refusals nobody reads in SAM's windows: other programs' databases, services and administration, and the parts of a longer technical line.
INNER = {'database_configuration.rs', 'pmdb.rs', 'rest.rs', 'review.rs', 'soap.rs', 'compat_database.rs', 'project_checker_sql.rs', 'resource_writeback.rs', 'schd.rs', 'obs_import.rs', 'eppm.rs', 'record_commit.rs', 'criticality.rs', 'top_down.rs', 'api.rs', 'ldif.rs', 'plan.rs', 'own.rs', 'network.rs', 'offline_ui.rs', 'reflection_ui.rs', 'files.rs'}

def refusal(l, calls, name, base):
    if name == 'files' or base in INNER or not any(c in REFUSED for c in calls[-3:]): return False
    s = re.sub(r'\{[^{}]*\}', '', text_of(l['text'])).strip()
    return len(re.findall(r'[A-Za-z]{2,}', s)) >= 3 and not re.search(r'::|\w_\w', s)

def text_of(literal):
    raw = re.match(r'b?r(#*)"(.*)"\1$', literal, re.S)
    if raw: return raw[2]
    s = re.sub(r'\\\r?\n\s*', '', literal[literal.index('"') + 1:-1])
    return re.sub(r'\\(u\{([0-9a-fA-F_]+)\}|x([0-9a-fA-F]{2})|.)', lambda m: chr(int(m[2], 16)) if m[2] else chr(int(m[3], 16)) if m[3] else {'n': '\n', 't': '\t', 'r': '\r', '0': '\0'}.get(m[1], m[1]), s, flags=re.S)

def places(template):
    return re.sub(r'\{\{|\}\}|\{[^{}]*\}', lambda m: {'{{': '{', '}}': '}'}.get(m[0], '{}'), template)

def texts(part=None):
    """Every text, in the order of the code, with the file it was first seen in."""
    out = {}
    if part != 'messages':
        for s in DATES + WORDS: out[s] = 'words'
    for name, roots in PARTS.items():
        if part and name != part: continue
        for root in roots:
            for path in sorted(glob.glob(os.path.join(ROOT, root, '**', '*.rs'), recursive=True)):
                base = os.path.basename(path)
                if re.search(r'(?i)credential|secret', path): continue  # off limits to tools that read or change files
                if 'headless' in base or base in ('tests.rs', 'lang.rs', 'probe.rs', 'test_dir.rs') or os.sep + 'tests' + os.sep in path: continue
                for l in literals(open(path, encoding='utf-8').read()):
                    if l['test'] or l['text'].startswith('b'): continue
                    calls = [c for c, _ in l['calls']]; shown = any(c in SHOWN for c in calls)
                    piece = None if shown or l['const'] or calls[-1:] and calls[-1] in ('println!', 'eprintln!', 'print!', 'include_str!', 'include_bytes!', '.find', '.split_once', '.replace', 'need', 'ask') else part_of(l['text'])
                    if not shown and (not (piece or phrase(l['text']) or begins(l['text']) or refusal(l, calls, name, base)) or any(HIDDEN.search(c) for c in calls[-2:])): continue
                    if l['next'] == '=>' and not shown: continue
                    made = calls[-1:] and calls[-1] in ('format!', 'write!', 'writeln!', 'bail!', 'anyhow!')
                    s = piece or text_of(l['text']); s = places(s) if made or shown and 'format!' in calls else s
                    s = s.replace('\r\n', '\n')
                    if not shown and not l['const']: s = s.strip(' ')  # the program looks a part up without the blanks around it
                    if s in KEEP or '\t' in s or not re.search(r'[A-Za-z]{2}', re.sub(r'\{\d*\}', '', s)) or re.match(r'^(https?://|[a-z_]+\.[a-z_.]+$|--)', s) or re.search(r'\b(SELECT|INSERT INTO|UPDATE|DELETE FROM|CREATE TABLE)\b.*\b(FROM|VALUES|SET|\()', s, re.S): continue
                    out.setdefault(s, base)
    return out

def line(s): return s.replace('\n', '\\n')

def read(code):
    path = os.path.join(LANG, code + '.txt'); out = {}
    if not os.path.exists(path): return out
    for entry in open(path, encoding='utf-8').read().replace('\r\n', '\n').split('\n\n'):
        rows = [r for r in entry.split('\n') if r and not r.startswith('# name: ')]
        if len(rows) == 2: out[rows[0]] = rows[1]
        elif rows: raise SystemExit(f'{code}: an entry has {len(rows)} lines: {rows[0][:80]}')
    return out

def write(code, words, order):
    keys = sorted(words, key=lambda k: (order.get(k, 1 << 30), k))
    with open(os.path.join(LANG, code + '.txt'), 'w', encoding='utf-8', newline='\n') as f: f.write(f'# name: {NAMES[code]}\n\n' + '\n'.join(f'{k}\n{words[k]}\n' for k in keys))

def faults(english, told, code=''):
    slots = lambda s: sorted(int(n) if n else i for i, n in enumerate(re.findall(r'\{(\d*)\}', s)))
    out = []
    if slots(english) != slots(told): out.append('places')
    if len(re.findall(r'(?<!&)&(?=\w)', english)) == 1 and english.startswith('&') and '&' not in told and code[:2] not in ('zh', 'ja', 'ko', 'fa'): out.append('access letter')
    if english.count('\\n') != told.count('\\n'): out.append('new lines')
    if english[-1:] in '.:…' and told[-1:] not in '.:…。：।።؟!?؛»' : out.append('end')
    if not told.strip(): out.append('empty')
    return out

def main(argv):
    sys.stdout.reconfigure(encoding='utf-8'); what = argv[0]
    if what in ('texts', 'missing'):
        have = read(argv[1]) if what == 'missing' else {}; part = next((a for a in argv[1:] if a in PARTS), None)
        for s in texts(part):
            if line(s) not in have: print(line(s))
    elif what == 'parts':
        folder, size = os.path.join(argv[1], 'parts'), int(argv[2]); os.makedirs(folder, exist_ok=True); first = len(glob.glob(os.path.join(folder, '*.txt'))); given = set()
        for p in glob.glob(os.path.join(folder, '*.txt')): given |= {r.split('\t', 1)[1] for r in open(p, encoding='utf-8').read().splitlines()}
        rows = [line(s) for s in texts(argv[3] if len(argv) > 3 else None)]; rows = [r for r in rows if r not in given]; part, words, number = [], 0, len(given)
        for i, r in enumerate(rows):
            number += 1; part.append(f'{number}\t{r}'); words += len(r.split()) + 1
            if words >= size or i == len(rows) - 1: first += 1; open(os.path.join(folder, f'{first:02}.txt'), 'w', encoding='utf-8', newline='\n').write('\n'.join(part) + '\n'); part, words = [], 0
        print(f'{len(rows)} texts, {first} parts')
    elif what in ('add', 'join'):
        code = argv[1]; have = read(code); all_ = [line(s) for s in texts()]; order = {s: i for i, s in enumerate(all_)}; bad = 0
        if what == 'add': rows = open(argv[2], encoding='utf-8').read().splitlines()
        else:
            rows = []
            for p in sorted(glob.glob(os.path.join(argv[2], code, '[0-9]*.txt'))):
                english = dict(r.split('\t', 1) for r in open(os.path.join(argv[2], 'parts', os.path.basename(p)), encoding='utf-8').read().splitlines()); told = dict(r.split('\t', 1) for r in open(p, encoding='utf-8-sig').read().splitlines() if '\t' in r)
                rows += [f'{e}\t{told[n].strip()}' for n, e in english.items() if n in told and e in order]
        for row in rows:
            if '\t' not in row: continue
            english, told = row.split('\t', 1); f = ['not a text of SAM'] if english not in order else faults(english, told, code)
            if f: bad += 1; print(', '.join(f), '|', english[:90], '|', told[:90])
            else: have[english] = told
        write(code, have, order); print(f'{code}: {len(have)} of {len(all_)} texts, {bad} refused')
        return 1 if bad else 0
    elif what == 'check':
        codes = argv[1:] or [os.path.basename(p)[:-4] for p in glob.glob(os.path.join(LANG, '*.txt'))]; all_ = [line(s) for s in texts()]; known = set(all_); worst = 0
        for code in codes:
            have = read(code); bad = [(f, k) for k, v in have.items() if (f := faults(k, v, code))]; old = [k for k in have if k not in known]
            print(f'{code}: {sum(s in have for s in all_)} of {len(all_)} texts, {len(bad)} faults, {len(old)} no longer in SAM')
            for f, k in bad[:20]: print('  ', ', '.join(f), '|', k[:100])
            worst |= bool(bad)
        return worst
    elif what == 'unseen':
        asked = {json.loads(re.sub(r'\\u\{([0-9a-f]+)\}', lambda m: json.dumps(chr(int(m[1], 16)))[1:-1], r).replace("\\'", "'")) for r in open(argv[1], encoding='utf-8').read().splitlines()}
        seen = collections.Counter(); where = {}
        def walk(v, at):
            if isinstance(v, dict):
                for k, x in v.items(): walk(x, v.get('title') or v.get('caption') or at) if not (k in ('label', 'text', 'title', 'name', 'value') and isinstance(x, str)) else (seen.update([x]), where.setdefault(x, at))
            elif isinstance(v, list):
                for x in v: walk(x, at) if not isinstance(x, str) else (seen.update([x]), where.setdefault(x, at))
        for p in argv[2:]: walk(json.load(open(p, encoding='utf-8')), '')
        plain = lambda s: s.replace('&', '').strip(); have = {plain(a) for a in asked}
        for s, n in seen.most_common():
            if plain(s) not in have and re.search(r'[A-Za-z]{3}', s): print(n, '|', line(s)[:140], '|', where[s])
    else: raise SystemExit(__doc__)
    return 0

if __name__ == '__main__': raise SystemExit(main(sys.argv[1:]))
