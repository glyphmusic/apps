import glob,re,sys
out=sys.argv[1]; css=''.join(open(f,encoding='utf-8').read() for f in glob.glob('glyph-ui/dist/assets/*.css'))
def row(cls,name,tint,blur):
    st=f'--glass-blur:{blur}px;--glass-saturation:1.45;--glass-tint:{tint};--glass-rim:.75;'
    el=lambda kind,part,h,w='100%',r='',extra='':f'<div data-liquid="{kind}" {extra} {part} style="position:relative;height:{h}px;width:{w};border-radius:{r or "28px"};display:flex;align-items:center;justify-content:center;gap:18px;color:#fff;font:600 13px -apple-system;flex:none"><span>{name} {kind}</span><span style="opacity:.7">Dim text</span></div>'
    return f'<section data-cls="{cls}" style="{st}">'+el('bar','data-part="mini-bar"',52)+el('bar','data-part="tab-bar"',56)+el('panel','class="menu" role="menu"',74)+'</section>'
rows=row('liquid-glass','CSS',.54,4.2)+row('liquid-glass system-glass','SYS reg',.54,4.2)+row('liquid-glass system-glass','SYS thick',.72,11)+row('liquid-glass system-glass system-glass-clear','SYS clear',.34,.5)
# one document per row: the switch is a class on <html>
m=re.findall(r'<section data-cls="(.*?)" style="(.*?)">(.*?)</section>',rows,re.S)
open(out+'/app.css','w',encoding='utf-8').write(css)
frames=''
for i,(c,s,b) in enumerate(m):
    open(f'{out}/f{i}.html','w').write(f'<!doctype html><html class="{c} compact" style="{s};color-scheme:dark;background:#000"><meta name=viewport content="width=device-width"><link rel=stylesheet href=app.css><body style="margin:0"><div class="root" style="all:unset;position:fixed;inset:0;display:flex;flex-direction:column;gap:8px;padding:8px;box-sizing:border-box;background:repeating-linear-gradient(60deg,#ff5c8a 0 26px,#ffd166 26px 52px,#111 52px 78px,#3b82f6 78px 104px,#fff 104px 120px)">{b}</div></body></html>')
open(out+'/probe.html','w').write('<!doctype html><meta name=viewport content="width=device-width,initial-scale=1"><style>body{margin:0;padding-top:50px;background:#000;display:flex;flex-wrap:wrap}iframe{border:0;height:215px;width:min(100%,480px)}</style><i data-liquid hidden></i>'+''.join(f'<iframe src=f{i}.html></iframe>' for i in range(len(m))))
