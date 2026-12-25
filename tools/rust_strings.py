"""Reads Rust source well enough to say, for every string literal: where it is, which call it is an argument of (and which one), and
whether it sits in a const, a pattern, an attribute, a macro or test code. No dependency; used by the language tools."""
import re
TOK = re.compile(r'''(?P<ws>\s+)|(?P<lc>//[^\n]*)|(?P<bc>/\*)|(?P<raw>b?r(?P<h>\#*)")|(?P<s>b?"(?:[^"\\]|\\.|\\\n)*")|(?P<ch>b?'(?:[^'\\]|\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.))')|(?P<life>'[A-Za-z_]\w*)|(?P<id>[A-Za-z_]\w*)|(?P<num>\d[\w.]*?(?=\.\.|[^\w.]|$)|\d)|(?P<p>::|=>|==|!=|<=|>=|->|&&|\|\||\.\.=|\.\.|.)''', re.S)
def tokens(src):
    i, out = 0, []
    while i < len(src):
        m = TOK.match(src, i)
        if not m: raise ValueError((i, src[i:i+40]))
        k = m.lastgroup if m.lastgroup != 'h' else 'raw'
        if m.group('raw'):
            end = src.index('"' + m.group('h'), m.end()) + 1 + len(m.group('h')); out.append(('rs', src[i:end], i)); i = end; continue
        if m.group('bc'):
            d, j = 1, m.end()
            while d:
                n = re.compile(r'/\*|\*/').search(src, j); d += 1 if n.group() == '/*' else -1; j = n.end()
            i = j; continue
        if k not in ('ws', 'lc'): out.append((k, m.group(), i))
        i = m.end()
    return out
CLOSE = {'(': ')', '[': ']', '{': '}'}
def literals(src):
    """Yields dicts: at, text (with quotes), callee ('.label', 'kit::cmd', 'format!' ...), arg (index), stack (outer callees), const, test, prev, next."""
    t = tokens(src); stack = []; angle = 0; test_depth = None; const_depth = None; pend_test = False
    for n, (k, v, at) in enumerate(t):
        if v == '#' and n + 1 < len(t) and t[n+1][1] in '[!':
            j = n + (2 if t[n+1][1] == '!' else 1); d = 0; body = ''
            for q in range(j, len(t)):
                body += t[q][1]; d += t[q][1] == '['; d -= t[q][1] == ']'
                if not d: break
            if re.search(r'cfg\((all\()?test|^\[test\]|tokio::test', body): pend_test = True
            stack_attr = q
            for x in range(n, q + 1): t[x] = (t[x][0], t[x][1] if t[x][0] not in ('s', 'rs') else '', t[x][2])
            continue
        if v in CLOSE:
            callee = ''
            if v == '(' or (n and t[n-1][1] == '!'):
                j = n - 1; bang = ''
                if j >= 0 and t[j][1] == '!': bang = '!'; j -= 1
                if j >= 0 and t[j][1] == '>':  # turbofish
                    d = 0
                    while j >= 0:
                        d += t[j][1] == '>'; d -= t[j][1] == '<'; j -= 1
                        if not d: break
                    if j >= 0 and t[j][1] == '::': j -= 1
                if j >= 0 and t[j][0] == 'id':
                    callee = t[j][1]; j -= 1
                    if j >= 0 and t[j][1] == '.': callee = '.' + callee
                    elif j >= 0 and t[j][1] == '::' and t[j-1][0] == 'id': callee = t[j-1][1] + '::' + callee
                    elif j >= 0 and t[j][1] == 'fn': callee = 'fn ' + callee
                callee += bang
            if v == '{' and pend_test and test_depth is None: test_depth = len(stack); pend_test = False
            stack.append([v, callee, 0, at]); continue
        if v in ')]}' and k == 'p':
            if stack: stack.pop()
            if test_depth is not None and len(stack) <= test_depth: test_depth = None
            continue
        if v == ';':
            if const_depth is not None and len(stack) <= const_depth: const_depth = None
            if test_depth is None: pend_test = False
        if k == 'id' and v in ('const', 'static') and n + 1 < len(t) and (t[n+1][0] == 'id' and t[n+1][1] not in ('fn', 'move')): const_depth = len(stack) if const_depth is None else const_depth
        if v == ',' and stack: stack[-1][2] += 1
        if k in ('s', 'rs') and v:
            calls = [(c[1], c[2]) for c in stack if c[1]]
            inner = stack[-1] if stack else ['', '', 0, 0]
            yield dict(at=at, text=v, callee=inner[1], arg=inner[2], bracket=inner[0], outer=calls[-1] if calls else ('', 0), calls=calls, const=const_depth is not None, test=test_depth is not None,
                       prev=t[n-1][1] if n else '', prev2=t[n-2][1] if n > 1 else '', next=t[n+1][1] if n + 1 < len(t) else '', next2=t[n+2][1] if n + 2 < len(t) else '')
def phrase(v):
    s = v.strip('b').strip('"')
    return bool(re.search(r'[A-Za-z]{2}', s)) and bool(re.match(r'^[&A-Z(“"]', s)) and (' ' in s or bool(re.match(r'^&?[A-Z][a-z&]+(\.\.\.|…|:)?$', s)))
