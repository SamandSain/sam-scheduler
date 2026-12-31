# apply.py FOLDER: puts the opening page beside this file into a built browser app, and compresses the program ahead of time (.br beside the
#.wasm, which the server sends as it is: half of what a server squeezes on the fly). Called by tools/package-web.sh.
import pathlib, re, subprocess, sys
dst, here = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[0]).resolve().parent
wasm = next(dst.glob('*.wasm')); br = pathlib.Path(str(wasm) + '.br')
squeeze = "const z=require('zlib'),f=require('fs'),p=z.constants,b=f.readFileSync(process.argv[1]);f.writeFileSync(process.argv[2],z.brotliCompressSync(b,{params:{[p.BROTLI_PARAM_QUALITY]:11,[p.BROTLI_PARAM_LGWIN]:24,[p.BROTLI_PARAM_SIZE_HINT]:b.length}}))"
subprocess.run(['node', '-e', squeeze, str(wasm), str(br)], check=True)
js = (here / 'opening.js').read_text('utf-8').replace('__TOTAL__', str(wasm.stat().st_size)).replace('__SENT__', str(br.stat().st_size)).replace('__URL__', f'/web/{wasm.name}')
style, body = (here / 'opening.html').read_text('utf-8').strip().split('</style>'); page = (dst / 'index.html').read_text('utf-8')
def once(pattern, new):
    global page
    page, n = re.subn(pattern, lambda _: new, page, flags=re.S)
    if n != 1: sys.exit(f'The page has changed: {pattern} stands in it {n} times.')
once(r'<div id="sam_loading">.*?</div>', body.strip() + '\n  <script>{\n' + js + '}</script>')
once(r"module_or_path: '/web/[^']*\.wasm'", 'module_or_path: await window.samProgram')
once(r'<link rel="preload" href="/web/[^"]*\.wasm"[^>]*>', '')   # the page's own script asks for the program, once
once(r'</head>', style + '</style></head>')
(dst / 'index.html').write_text(page, 'utf-8', newline='\n'); print(f'opening page in; {wasm.stat().st_size} bytes sent as {br.stat().st_size}')
