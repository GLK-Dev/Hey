exec(open('/home/claude/tablet/screens2.py').read())
NOTEXT='*{color:transparent!important;text-shadow:none!important;-webkit-text-fill-color:transparent!important}svg text{fill:transparent!important}'
CURVE={'industrial-dark':'cubic-bezier(.2,.8,.2,1)','night-ops':'steps(6,end)','zeta':'linear'}
TAP='.tap{position:absolute;width:46px;height:46px;margin:-23px 0 0 -23px;border-radius:50%;background:rgba(255,255,255,.28);box-shadow:0 0 0 2px rgba(255,255,255,.65);z-index:50;opacity:0}'
def L(inner,anim,extra=''): return f'<div style="position:absolute;inset:0;animation:{anim};{extra}">{inner}</div>'
def A(name,dur,k): return f'{name} {dur}s {CURVE[k]} infinite both'
def strip_wall(s): return s.replace('<div class="wall"></div>','')
CL={}
def clip(name,dur,w=1280,h=800):
    def d(f): CL[name]=(f,dur,w,h); return f
    return d
@clip('01-unlock',3.2)
def _(k):
    css='''@keyframes lk{0%,22%{transform:none;opacity:1}48%,82%{transform:translateY(-100%);opacity:0}83%,100%{transform:none;opacity:1}}
@keyframes hm{0%,22%{transform:scale(.94);opacity:.4}48%,82%{transform:none;opacity:1}83%,100%{transform:scale(.94);opacity:.4}}
@keyframes f1{0%,18%{opacity:0;top:770px}22%{opacity:1;top:770px}46%{opacity:1;top:380px}50%,100%{opacity:0;top:380px}}'''
    return L(home(k),A('hm',3.2,k))+L(lock(k),A('lk',3.2,k))+f'<div class="tap" style="left:640px;animation:{A("f1",3.2,k)}"></div>',css
@clip('02-app-open-close',4.0)
def _(k):
    css='''@keyframes ap{0%,14%{transform:scale(.06);opacity:0}34%,62%{transform:none;opacity:1}82%,100%{transform:scale(.06);opacity:0}}
@keyframes hb{0%,14%{transform:none;filter:none}34%,62%{transform:scale(1.04);filter:brightness(.6)}82%,100%{transform:none;filter:none}}
@keyframes t1{0%,6%{opacity:0;transform:scale(1)}9%{opacity:1;transform:scale(.8)}14%,100%{opacity:0}}
@keyframes t2{0%,60%{opacity:0;top:770px}63%{opacity:1;top:770px}78%{opacity:1;top:420px}81%,100%{opacity:0;top:420px}}'''
    return L(home(k),A('hb',4,k))+L(settings(k),A('ap',4,k),'transform-origin:892px 196px;overflow:hidden')+f'<div class="tap" style="left:892px;top:196px;animation:{A("t1",4,k)}"></div><div class="tap" style="left:640px;animation:{A("t2",4,k)}"></div>',css
@clip('03-app-switcher',3.4)
def _(k):
    css='''@keyframes sw{0%,16%{transform:none}40%,74%{transform:translate(-150px,30px) scale(.5)}92%,100%{transform:none}}
@keyframes cb{0%,20%{transform:translateX(700px);opacity:0}44%,72%{transform:none;opacity:1}90%,100%{transform:translateX(700px);opacity:0}}
@keyframes ca{0%,20%{transform:translateX(-700px);opacity:0}44%,72%{transform:none;opacity:1}90%,100%{transform:translateX(-700px);opacity:0}}
@keyframes f{0%,12%{opacity:0;top:770px}15%{opacity:1;top:770px}36%{opacity:1;top:560px}40%,100%{opacity:0;top:560px}}'''
    card=lambda x,anim,body: f'<div class="chm" style="position:absolute;left:{x}px;top:230px;width:320px;height:200px;background:var(--bg);box-shadow:inset 0 0 0 1px var(--line),0 20px 40px rgba(0,0,0,.5);overflow:hidden;animation:{anim}">{body}</div>'
    bb=f'<div style="padding:18px"><div class="ch" style="height:90px;background:var(--raised)"></div><div style="height:12px;background:var(--line);margin-top:18px;width:80%"></div><div style="height:12px;background:var(--line);margin-top:10px;width:55%"></div></div>'
    tb=f'<div style="transform:scale(.25);transform-origin:0 0;width:400%;height:400%">{term_body()}</div>'
    bg=f'<div class="wall"></div><div style="position:absolute;inset:0;background:var(--scrim)"></div>'
    return bg+card(40,A('ca',3.4,k),tb)+card(920,A('cb',3.4,k),bb)+L(settings(k),A('sw',3.4,k),'overflow:hidden;box-shadow:0 30px 60px rgba(0,0,0,.6)')+f'<div class="tap" style="left:640px;animation:{A("f",3.4,k)}"></div>',css
@clip('04-quick-settings',3.0)
def _(k):
    css='''@keyframes qs{0%,16%{transform:translateY(-100%);opacity:0}40%,72%{transform:none;opacity:1}92%,100%{transform:translateY(-100%);opacity:0}}
@keyframes f{0%,12%{opacity:0;top:20px}16%{opacity:1;top:20px}38%{opacity:1;top:360px}42%,100%{opacity:0;top:360px}}'''
    return L(home(k),'none')+L(strip_wall(qs(k)).replace('background:var(--scrim)','background:var(--scrim);opacity:.85'),A('qs',3,k))+f'<div class="tap" style="left:1100px;animation:{A("f",3,k)}"></div>',css
@clip('05-bottom-sheet',3.0,800,1280)
def _(k):
    css='''@keyframes sh{0%,16%{transform:translateY(100%)}40%,72%{transform:none}92%,100%{transform:translateY(100%)}}
@keyframes sc{0%,16%{opacity:0}40%,72%{opacity:.6}92%,100%{opacity:0}}
@keyframes lp{0%,4%{opacity:0;transform:scale(1)}8%{opacity:1;transform:scale(1)}16%{opacity:1;transform:scale(1.5)}18%,100%{opacity:0}}'''
    t=tracker_p(k); i=t.index('<div class="chm"'); j=t.index('<div class="hi">')
    sheet=t[i:j]; base=t[:t.index('<div style="position:absolute;inset:0;background:var(--scrim)')]+'</div>'
    base=base.replace('</div></div>','</div></div>',1)
    return base+f'<div style="position:absolute;inset:0;background:var(--scrim);animation:{A("sc",3,k)}"></div>'+L(sheet,A('sh',3,k))+f'<div class="tap" style="left:668px;top:260px;animation:{A("lp",3,k)}"></div>',css
@clip('06-split-view',3.8)
def _(k):
    css='''@keyframes lw{0%,30%{right:8px}52%,80%{right:520px}94%,100%{right:8px}}
@keyframes rw{0%,30%{transform:translateX(560px);opacity:0}52%,80%{transform:none;opacity:1}94%,100%{transform:translateX(560px);opacity:0}}
@keyframes dk{0%,6%{transform:translate(-50%,140px)}16%,30%{transform:translate(-50%,0)}40%,100%{transform:translate(-50%,140px)}}
@keyframes gh{0%,18%{opacity:0;left:600px;top:740px}22%{opacity:1;left:600px;top:740px;transform:scale(1.15)}44%{opacity:1;left:1010px;top:380px;transform:scale(1.4)}50%,100%{opacity:0;left:1010px;top:380px}}'''
    lw=f'<div class="ch" style="position:absolute;left:8px;top:36px;bottom:24px;background:var(--bg);overflow:hidden;box-shadow:inset 0 0 0 1px var(--line);animation:{A("lw",3.8,k)}">{win_hdr("Tracker",AP["tracker"])}<div style="height:calc(100% - 48px)">{tracker_body(4)}</div></div>'
    rw=f'<div class="ch" style="position:absolute;left:776px;top:36px;right:8px;bottom:24px;background:var(--bg);overflow:hidden;box-shadow:inset 0 0 0 1px var(--line);animation:{A("rw",3.8,k)}">{win_hdr("Terminal",SY["terminal"])}<div style="height:calc(100% - 48px)">{term_body()}</div></div>'
    dk=dock(DOCK,run=('tracker',)).replace('class="dock ch"',f'class="dock ch" style="animation:{A("dk",3.8,k)}"')
    gh=f'<img src="{SY["terminal"]}" style="position:absolute;width:56px;height:56px;margin:-28px;z-index:30;filter:drop-shadow(0 10px 18px rgba(0,0,0,.6));animation:{A("gh",3.8,k)}">'
    return f'<div class="scr" style="width:1280px;height:800px;background:var(--surface)">{sbar()}{lw}{rw}{dk}{gh}<div class="hi"></div></div>',css
@clip('07-slide-over',3.0)
def _(k):
    css='''@keyframes so{0%,16%{transform:translateX(420px)}40%,72%{transform:none}92%,100%{transform:translateX(420px)}}
@keyframes f{0%,12%{opacity:0;left:1270px}16%{opacity:1;left:1270px}38%{opacity:1;left:1000px}42%,100%{opacity:0;left:1000px}}'''
    s=split(k).replace('position:absolute;right:40px;top:92px;',f'position:absolute;right:40px;top:92px;animation:{A("so",3,k)};')
    return s+f'<div class="tap" style="top:300px;animation:{A("f",3,k)}"></div>',css
@clip('08-keyboard',2.8)
def _(k):
    css='''@keyframes kb{0%,14%{transform:translateY(100%)}36%,70%{transform:none}90%,100%{transform:translateY(100%)}}
@keyframes t{0%,4%{opacity:0;transform:scale(1)}8%{opacity:1;transform:scale(.8)}13%,100%{opacity:0}}'''
    s=term_kb(k).replace('padding:10px 14px 26px;',f'padding:10px 14px 26px;animation:{A("kb",2.8,k)};')
    return s+f'<div class="tap" style="left:300px;top:260px;animation:{A("t",2.8,k)}"></div>',css
@clip('09-rotate',3.6,1280,1280)
def _(k):
    css='''@keyframes ls{0%,24%{transform:none;opacity:1}52%,76%{transform:rotate(-90deg) scale(.98);opacity:0}96%,100%{transform:none;opacity:1}}
@keyframes pt{0%,24%{transform:rotate(90deg) scale(.98);opacity:0}52%,76%{transform:none;opacity:1}96%,100%{transform:rotate(90deg) scale(.98);opacity:0}}'''
    return f'<div style="position:absolute;inset:0;background:#08090C"></div><div style="position:absolute;left:0;top:240px;width:1280px;height:800px;animation:{A("ls",3.6,k)}">{home(k)}</div><div style="position:absolute;left:240px;top:0;width:800px;height:1280px;animation:{A("pt",3.6,k)}">{home_p(k)}</div>',css
@clip('10-long-press',3.0)
def _(k):
    css='''@keyframes lift{0%,8%{transform:none;box-shadow:none}26%,76%{transform:scale(1.08);box-shadow:inset 0 0 0 2px var(--accent),0 16px 30px rgba(0,0,0,.55)}92%,100%{transform:none;box-shadow:none}}
@keyframes ring{0%,6%{opacity:0;transform:scale(.6)}10%{opacity:1;transform:scale(.6)}24%{opacity:.9;transform:scale(1.9)}28%,100%{opacity:0;transform:scale(1.9)}}
@keyframes as{0%,26%{opacity:0;transform:translateY(-10px) scale(.96)}36%,76%{opacity:1;transform:none}88%,100%{opacity:0;transform:translateY(-10px) scale(.96)}}'''
    items=[('file','Открыть'),('folder','Открыть в новом окне'),('done','Переименовать'),('network','Отправить'),('trash','В корзину')]
    sheet='<div id="as" class="chm" style="position:absolute;width:320px;background:var(--surface);box-shadow:inset 0 0 0 1px var(--line),0 20px 40px rgba(0,0,0,.55),var(--bev);overflow:hidden;opacity:0;z-index:20;animation:'+A('as',3,k)+'">'+''.join(f'<div class="row"><img class="ico" src="{SM[ic]}">{n}</div>' for ic,n in items)+'</div>'
    js=f'''<script>(()=>{{const el=[...document.querySelectorAll('div')].find(d=>d.children.length==0&&d.textContent.trim()=='отчёт.md');const t=el.parentElement;t.style.animation='{A("lift",3,k)}';t.style.position='relative';t.style.zIndex=10;const r=t.getBoundingClientRect();const s=document.getElementById('as');s.style.left=(r.right+16)+'px';s.style.top=(r.top)+'px';const g=document.getElementById('rg');g.style.left=(r.left+r.width/2)+'px';g.style.top=(r.top+r.height/2-10)+'px';}})()</script>'''
    return f'<div class="scr" style="width:1280px;height:800px">{sbar()}<div style="position:absolute;left:0;right:0;top:32px;bottom:0">{tracker_body(5)}</div>{sheet}<div id="rg" class="tap" style="animation:{A("ring",3,k)}"></div><div class="hi"></div></div>'+js,css
@clip('11-page-swipe',3.2)
def _(k):
    css='''@keyframes pg{0%,18%{transform:none}42%,72%{transform:translateX(-1280px)}94%,100%{transform:none}}
@keyframes d0{0%,18%{width:22px;opacity:1}42%,72%{width:8px;opacity:.5}94%,100%{width:22px;opacity:1}}
@keyframes d1{0%,18%{width:8px;opacity:.5}42%,72%{width:22px;opacity:1}94%,100%{width:8px;opacity:.5}}
@keyframes f{0%,14%{opacity:0;left:1000px}18%{opacity:1;left:1000px}40%{opacity:1;left:300px}44%,100%{opacity:0;left:300px}}'''
    pages=f'<div style="position:absolute;left:0;top:160px;width:2560px;display:flex;animation:{A("pg",3.2,k)}"><div style="width:1280px;display:flex;justify-content:center">{appgrid(6,APPS[:12])}</div><div style="width:1280px;display:flex;justify-content:center">{appgrid(6,APPS[12:]+APPS[:2])}</div></div>'
    dts=f'<div style="display:flex;gap:10px;justify-content:center"><i style="display:block;height:8px;background:var(--accent);animation:{A("d0",3.2,k)}"></i><i style="display:block;height:8px;background:var(--accent);animation:{A("d1",3.2,k)}"></i><i style="display:block;width:8px;height:8px;background:var(--muted);opacity:.5"></i></div>'
    return f'<div class="scr" style="width:1280px;height:800px"><div class="wall"></div><div style="position:absolute;inset:0;background:var(--scrim);opacity:.45"></div>{sbar()}<div style="position:absolute;left:0;right:0;top:64px;display:flex;justify-content:center">{search()}</div>{pages}<div style="position:absolute;left:0;right:0;bottom:124px">{dts}</div>{dock(DOCK,run=("tracker","terminal"))}<div class="tap" style="top:330px;animation:{A("f",3.2,k)}"></div><div class="hi"></div></div>',css
@clip('12-pull-to-refresh',2.8)
def _(k):
    css='''@keyframes pl{0%,12%{transform:none}34%,66%{transform:translateY(96px)}84%,100%{transform:none}}
@keyframes sp{0%,12%{opacity:0;transform:rotate(0)}34%{opacity:1}66%{opacity:1;transform:rotate(720deg)}80%,100%{opacity:0;transform:rotate(900deg)}}
@keyframes f{0%,8%{opacity:0;top:200px}12%{opacity:1;top:200px}34%{opacity:1;top:330px}38%,100%{opacity:0;top:330px}}'''
    tb=tracker_body(5).replace('display:grid;grid-template-columns:repeat(5,1fr);gap:8px;padding:16px',f'display:grid;grid-template-columns:repeat(5,1fr);gap:8px;padding:16px;animation:{A("pl",2.8,k)}')
    spin=f'<div style="position:absolute;left:{240+(1040)//2-18}px;top:110px;width:36px;height:36px;border:4px solid var(--line);border-top-color:var(--accent);border-right-color:var(--accent);animation:{A("sp",2.8,k)}"></div>'
    return f'<div class="scr" style="width:1280px;height:800px">{sbar()}<div style="position:absolute;left:0;right:0;top:32px;bottom:0;overflow:hidden">{tb}</div>{spin}<div class="tap" style="left:760px;animation:{A("f",2.8,k)}"></div><div class="hi"></div></div>',css
@clip('13-swipe-row',2.8)
def _(k):
    css='''@keyframes rw{0%,14%{transform:none}36%,70%{transform:translateX(-200px)}90%,100%{transform:none}}
@keyframes f{0%,10%{opacity:0;left:900px}14%{opacity:1;left:900px}34%{opacity:1;left:700px}38%,100%{opacity:0;left:700px}}'''
    files=[('folder','Документы'),('folder','Проекты'),('file','отчёт.md'),('file','схема.svg'),('file','notes.txt'),('file','build.log'),('disk','heos.iso')]
    rows=''
    for i,(ic,n) in enumerate(files):
        src=SY['folder'] if ic=='folder' else SM['file'] if ic=='file' else SY['disk']
        r=f'<div class="row" style="min-height:72px;background:var(--bg);{"animation:"+A("rw",2.8,k)+";position:relative;z-index:2" if i==2 else ""}"><img src="{src}" style="width:40px;height:40px"><div><div>{n}</div><div class="s">сегодня</div></div></div>'
        if i==2: r=f'<div style="position:relative;background:var(--error)"><div style="position:absolute;right:100px;top:0;bottom:0;width:100px;background:var(--signal)"></div>{r}</div>'
        rows+=r
    return f'<div class="scr" style="width:1280px;height:800px">{sbar()}<div style="position:absolute;left:0;right:0;top:32px">{win_hdr("Tracker",AP["tracker"])}</div><div style="position:absolute;left:200px;right:200px;top:110px">{rows}</div><div class="tap" style="top:{110+72*2+36}px;animation:{A("f",2.8,k)}"></div><div class="hi"></div></div>',css
@clip('14-stylus-ink',3.4)
def _(k):
    T=TH[k]
    css='''@keyframes dr{0%{stroke-dashoffset:1}100%{stroke-dashoffset:0}}'''
    paths=[scrib(160,200+i*56,520-(i%3)*90,8,i+1) for i in range(4)]
    n=len(paths); segs=''
    for i,d in enumerate(paths):
        segs+=f'<path pathLength="1" d="{d}" fill="none" stroke="{T["ink"]}" stroke-width="2.8" stroke-linecap="round" stroke-dasharray="1 1" style="animation:dr{i} 3.4s linear infinite both"/>'
        a0=8+i*18; a1=a0+16
        css+=f'@keyframes dr{i}{{0%,{a0}%{{stroke-dashoffset:1}}{a1}%,90%{{stroke-dashoffset:0}}91%,100%{{stroke-dashoffset:1}}}}'
    box=f'<polygon pathLength="1" points="820,200 980,200 996,216 996,300 820,300" fill="none" stroke="{T["accent"]}" stroke-width="4" stroke-dasharray="1 1" style="animation:bx 3.4s linear infinite both"/>'
    css+='@keyframes bx{0%,80%{stroke-dashoffset:1}88%,90%{stroke-dashoffset:0}91%,100%{stroke-dashoffset:1}}'
    paper='background:var(--bg);background-image:linear-gradient(var(--line) 1px,transparent 1px);background-size:100% 56px;background-position:0 30px'
    return f'<div class="scr" style="width:1280px;height:800px">{sbar()}<div style="position:absolute;left:0;right:0;top:32px">{win_hdr("Заметки",AP["editor"])}</div><div style="position:absolute;left:0;right:0;top:80px;bottom:0;{paper}"></div><svg style="position:absolute;left:0;top:0" width="1280" height="800">{segs}{box}</svg><div class="hi"></div></div>',css
@clip('15-pointer-hover',3.0)
def _(k):
    css='''@keyframes pm{0%{left:880px;top:560px}30%{left:700px;top:240px}55%,70%{left:700px;top:240px}100%{left:880px;top:560px}}
@keyframes hv{0%,26%{background:transparent}32%,72%{background:var(--raised);box-shadow:inset 0 0 0 1px var(--accent)}80%,100%{background:transparent}}
@keyframes mn{0%,50%{opacity:0;transform:scale(.96)}56%,74%{opacity:1;transform:none}80%,100%{opacity:0;transform:scale(.96)}}'''
    s=kbmouse(k)
    s=s.replace('<svg style="position:absolute;left:486px;top:322px;','<svg style="position:absolute;animation:'+A('pm',3,k)+';')
    s=s.replace('position:absolute;left:470px;top:330px;width:250px;','position:absolute;left:712px;top:250px;width:250px;transform-origin:0 0;animation:'+A('mn',3,k)+';')
    js=f'''<script>(()=>{{const el=[...document.querySelectorAll('div')].find(d=>d.children.length==0&&d.textContent.trim()=='схема.svg');const t=el.parentElement;t.style.animation='{A("hv",3,k)}';}})()</script>'''
    return s+js,css
@clip('16-themes-sheet',3.0)
def _(k):
    out=''; css=''
    for i,kk in enumerate(TH):
        dur={'industrial-dark':280,'night-ops':220,'zeta':160}[kk]
        a0=16; a1=a0+dur/30; b0=72; b1=b0+dur/30
        css+=f'@keyframes ts{i}{{0%,{a0}%{{transform:translateY(100%)}}{a1:.1f}%,{b0}%{{transform:none}}{b1:.1f}%,100%{{transform:translateY(100%)}}}}'
        sheet='<div class="chm" style="position:absolute;left:16px;right:16px;bottom:0;height:360px;background:var(--surface);box-shadow:inset 0 0 0 1px var(--line),var(--bev);animation:ts'+str(i)+' 3s '+CURVE[kk]+' infinite both"><div style="width:44px;height:5px;background:var(--muted);margin:12px auto 16px"></div>'+''.join(f'<div class="row" style="min-height:60px"><img class="ico" src="{SM[ic]}"><span style="height:10px;width:{w}px;background:var(--line);display:block;color:transparent"></span></div>' for ic,w in [('file',160),('done',120),('network',140),('trash',100)])+'</div>'
        out+=f'<div style="position:absolute;left:{i*427}px;top:0;width:426px;height:800px;overflow:hidden;{vars_css(kk)}"><div class="wall" style="background:var(--wp) center/cover"></div><div style="position:absolute;inset:0;background:var(--scrim)"></div>{sheet}</div>'
    return out,css
