exec(open('/home/claude/tablet/base.py').read())
W,H=1280,800
def lock(k):
    n=lambda ic,app,t,txt: f'<div class="tile ch" style="display:flex;gap:14px;padding:14px 16px;align-items:flex-start;background:color-mix(in srgb,var(--surface) 90%,transparent)"><img src="{ic}" style="width:40px;height:40px"><div style="flex:1"><div style="display:flex;font-size:13px;color:var(--muted)"><b style="color:var(--ink);font-weight:600">{app}</b><span style="margin-left:auto">{t}</span></div><div style="font-size:15px;margin-top:4px">{txt}</div></div></div>'
    return f'''<div class="scr" style="width:{W}px;height:{H}px"><div class="wall"></div><div style="position:absolute;inset:0;background:linear-gradient(90deg,var(--scrim) 0,transparent 70%)"></div>{sbar()}
<div style="position:absolute;left:72px;top:150px"><div style="font-size:15px;letter-spacing:.12em;text-transform:uppercase;color:var(--accent);font-weight:700">Четверг, 4 декабря</div>
<div style="font-size:150px;font-weight:700;line-height:1;margin-top:8px;letter-spacing:-.02em">09:41</div>
<div style="display:flex;gap:10px;margin-top:22px;width:420px;flex-direction:column">{n(SY["safepoint"],"SafePoint","07:30","Точка восстановления создана")}{n(SY["packages"],"Пакеты","06:12","Доступно 3 обновления")}</div></div>
<div style="position:absolute;right:72px;bottom:70px;display:flex;gap:16px"><span class="btn icon lg tile ch" style="width:64px;height:64px"><img class="ico" src="{SY["display"]}" style="width:32px;height:32px"></span><span class="btn icon lg tile ch" style="width:64px;height:64px"><img class="ico" src="{AP["viewer"]}" style="width:32px;height:32px"></span></div>
<div style="position:absolute;left:0;right:0;bottom:30px;text-align:center;font-size:14px;color:var(--muted)">Проведите вверх, чтобы открыть</div><div class="hi"></div></div>'''
APPS=[('tracker','Tracker',AP),('browser','Браузер',AP),('editor','Редактор',AP),('terminal','Terminal',SY),('settings','Настройки',SY),('market','Market',AP),('games','Игры',AP),('music','Музыка',AP),('viewer','Просмотр',AP),('apus-studio','Apus Studio',AP),('system-monitor','Монитор',SY),('themes','Темы',SY),('safepoint','SafePoint',SY),('nvcontrol','NV Control',AP),('packages','Пакеты',SY),('tortor','Tortor',SY)]
def appgrid(cols,apps,size=72,gapx=56,gapy=34):
    return f'<div style="display:grid;grid-template-columns:repeat({cols},{size+40}px);column-gap:{gapx}px;row-gap:{gapy}px">'+''.join(f'<div style="text-align:center"><img src="{s[i]}" style="width:{size}px;height:{size}px"><div style="font-size:14px;margin-top:8px;font-weight:500;text-shadow:0 1px 3px #000">{n}</div></div>' for i,n,s in apps)+'</div>'
def dock(items,run=()):
    out=''
    for j,(i,s) in enumerate(items):
        if i=='|': out+='<span class="sep"></span>'; continue
        out+=f'<span class="{"run" if i in run else ""}"><img src="{s[i]}"></span>'
    return f'<div class="dock ch">{out}</div>'
DOCK=[('tracker',AP),('browser',AP),('terminal',SY),('editor',AP),('settings',SY),('|',None),('music',AP),('market',AP)]
def search(w=460,ph='Поиск приложений, файлов и настроек'):
    return f'<div class="tile ch" style="width:{w}px;height:52px;display:flex;align-items:center;gap:12px;padding:0 18px;background:color-mix(in srgb,var(--raised) 92%,transparent);box-shadow:inset 0 0 0 1px var(--line),var(--bev)"><img class="ico" src="{SM["search"]}"><span style="color:var(--muted);font-size:16px;white-space:nowrap">{ph}</span></div>'
def dots(n=3,a=0): return '<div style="display:flex;gap:10px;justify-content:center">'+''.join(f'<i style="display:block;width:{22 if j==a else 8}px;height:8px;background:{"var(--accent)" if j==a else "var(--muted)"};opacity:{1 if j==a else .5}"></i>' for j in range(n))+'</div>'
def home(k):
    return f'''<div class="scr" style="width:{W}px;height:{H}px"><div class="wall"></div><div style="position:absolute;inset:0;background:var(--scrim);opacity:.45"></div>{sbar()}
<div style="position:absolute;left:0;right:0;top:64px;display:flex;justify-content:center">{search()}</div>
<div style="position:absolute;left:0;right:0;top:160px;display:flex;justify-content:center">{appgrid(6,APPS[:12])}</div>
<div style="position:absolute;left:0;right:0;bottom:124px">{dots()}</div>{dock(DOCK,run=('tracker','terminal'))}<div class="hi"></div></div>'''
def qtile(ic,name,state,on=True,wide=False):
    st=f'background:var(--pfill);color:var(--pink);box-shadow:inset 0 0 0 2px var(--pline),var(--bev)' if on else 'background:var(--raised);box-shadow:var(--bev)'
    flt='' if not on or k_is_light() else ''
    return f'<div class="ch" style="{st};height:72px;display:flex;align-items:center;gap:12px;padding:0 16px;{"grid-column:span 2;" if wide else ""}"><img src="{ic}" style="width:30px;height:30px"><div><div style="font-weight:700;font-size:15px">{name}</div><div style="font-size:13px;opacity:.75">{state}</div></div></div>'
def k_is_light(): return False
def qs(k):
    tiles=qtile(SM['network'],'Wi-Fi','HeOS-Lab')+qtile(SY['sound'],'Bluetooth','2 устройства')+qtile(SY['themes'],'Тема',TH[k]['name'])+qtile(SY['display'],'Поворот','Заблокирован',False)+qtile(SY['security'],'Не беспокоить','Выключено',False)+qtile(SY['safepoint'],'SafePoint','Слот A',True)+qtile(SY['keyboard'],'Клавиатура','Русская',False)+qtile(SY['system-monitor'],'Режим','Производительность',False)
    notif=lambda ic,a,t,x,y: f'<div class="tile ch" style="display:flex;gap:12px;padding:14px;align-items:flex-start"><img src="{ic}" style="width:36px;height:36px"><div style="flex:1"><div style="display:flex;font-size:13px;color:var(--muted)"><b style="color:var(--ink)">{a}</b><span style="margin-left:auto">{t}</span></div><div style="font-size:15px;margin-top:3px">{x}</div><div style="font-size:13px;color:var(--muted);margin-top:2px">{y}</div></div></div>'
    return f'''<div class="scr" style="width:{W}px;height:{H}px"><div class="wall"></div><div style="position:absolute;inset:0;background:var(--scrim)"></div>{sbar()}
<div style="position:absolute;left:40px;top:56px;width:420px;display:flex;flex-direction:column;gap:10px"><div style="display:flex;align-items:center"><span class="lbl">Уведомления</span><span style="margin-left:auto;font-size:14px;color:var(--signal);font-weight:600">Очистить</span></div>
{notif(SY["safepoint"],"SafePoint","07:30","Точка восстановления создана","Слот A, 12,4 ГБ")}{notif(SY["packages"],"Пакеты","06:12","Доступно 3 обновления","Установить ночью")}{notif(AP["market"],"Market","Вчера","Apus Studio обновлено","Версия 2.4")}</div>
<div class="chm" style="position:absolute;right:28px;top:48px;width:560px;padding:22px;background:var(--surface);box-shadow:inset 0 0 0 1px var(--line),var(--bev)">
<div style="display:flex;align-items:baseline;margin-bottom:16px"><span style="font-size:40px;font-weight:700">09:41</span><span style="margin-left:12px;color:var(--muted)">Чт, 4 декабря</span><span style="margin-left:auto" class="btn icon tile ch"><img class="ico" src="{SM["settings"]}"></span></div>
<div style="display:grid;grid-template-columns:1fr 1fr;gap:10px">{tiles}</div>
<div style="display:flex;align-items:center;gap:16px;margin-top:22px"><img class="ico" src="{SY["display"]}"><div class="sl"><b style="width:68%"></b><i style="left:68%"></i></div></div>
<div style="display:flex;align-items:center;gap:16px;margin-top:26px"><img class="ico" src="{SY["sound"]}"><div class="sl"><b style="width:40%"></b><i style="left:40%"></i></div></div></div>
<div class="hi"></div></div>'''
def win_hdr(title,ic,w='100%'):
    return f'<div style="height:48px;display:flex;align-items:center;gap:10px;padding:0 10px 0 16px;background:var(--surface);border-bottom:1px solid var(--line)"><img src="{ic}" style="width:24px;height:24px"><b style="font-size:16px">{title}</b><span style="margin-left:auto;display:flex;gap:4px"><span style="width:28px;height:6px;background:var(--muted);opacity:.6;align-self:center"></span></span></div>'
def tracker_body(cols=5,sidebar=True,sel=()):
    files=[('folder','Документы'),('folder','Проекты'),('folder','Музыка'),('folder','Фото'),('folder','Загрузки'),('file','отчёт.md'),('file','схема.svg'),('file','heos.iso'),('file','notes.txt'),('file','build.log')]
    side=''.join(f'<div class="row" style="border:0;min-height:52px;{"background:var(--raised);box-shadow:inset 3px 0 0 var(--accent);" if i==0 else ""}"><img class="ico" src="{SM[ic]}">{n}</div>' for i,(ic,n) in enumerate([('home','Домашняя'),('folder','Документы'),('disk','HeOS'),('disk','Данные'),('network','Сеть'),('trash','Корзина')]))
    grid=''.join(f'<div class="ch" style="padding:14px 6px;text-align:center;{"background:color-mix(in srgb,var(--accent) 22%,transparent);box-shadow:inset 0 0 0 2px var(--accent);" if n in sel else ""}"><img src="{SY["folder"] if ic=="folder" else SY["disk"] if n.endswith(".iso") else SM["file"]}" style="width:64px;height:64px"><div style="font-size:14px;margin-top:6px">{n}</div></div>' for ic,n in files)
    tb=f'<div style="height:56px;display:flex;align-items:center;gap:8px;padding:0 12px;border-bottom:1px solid var(--line)"><span class="btn icon"><img class="ico" src="{SM["back"]}"></span><b style="font-size:17px">Домашняя</b><span style="margin-left:auto" class="btn icon"><img class="ico" src="{SM["search"]}"></span><span class="btn" style="height:44px">Выбрать</span></div>'
    return f'<div style="display:flex;height:100%">{f"<div style=\"width:240px;background:var(--surface);border-right:1px solid var(--line);padding-top:8px\">{side}</div>" if sidebar else ""}<div style="flex:1;display:flex;flex-direction:column">{tb}<div style="display:grid;grid-template-columns:repeat({cols},1fr);gap:8px;padding:16px">{grid}</div></div></div>'
def term_body(lines=12):
    L=['<span style="color:var(--accent)">~/heos</span> $ jam -q haiku-image','...patience...','<span style="color:var(--success)">✓</span> kernel_x86_64  2,1 МБ','<span style="color:var(--success)">✓</span> app_server     4,8 МБ','<span style="color:var(--success)">✓</span> Tracker        3,2 МБ','Сборка образа: heos.iso','<span style="color:var(--accent)">~/heos</span> $ <span style="background:var(--ink);color:var(--bg)"> </span>']
    return f'<div class="mono" style="background:var(--mono);height:100%;padding:16px;font-size:15px;line-height:1.7;color:var(--ink)">'+'<br>'.join(L)+'</div>'
def split(k):
    return f'''<div class="scr" style="width:{W}px;height:{H}px;background:var(--surface)">{sbar()}
<div class="ch" style="position:absolute;left:8px;top:36px;width:752px;bottom:24px;background:var(--bg);overflow:hidden;box-shadow:inset 0 0 0 1px var(--line)">{win_hdr("Tracker",AP["tracker"])}<div style="height:calc(100% - 48px)">{tracker_body(4)}</div></div>
<div style="position:absolute;left:760px;top:36px;width:16px;bottom:24px;display:flex;align-items:center;justify-content:center"><span style="width:6px;height:64px;background:var(--accent);box-shadow:var(--glow)"></span></div>
<div class="ch" style="position:absolute;left:776px;top:36px;right:8px;bottom:24px;background:var(--bg);overflow:hidden;box-shadow:inset 0 0 0 1px var(--line)">{win_hdr("Terminal",SY["terminal"])}<div style="height:calc(100% - 48px)">{term_body()}</div></div>
<div class="chm" style="position:absolute;right:40px;top:92px;width:320px;height:440px;background:var(--surface);box-shadow:inset 0 0 0 2px var(--accent),0 20px 50px rgba(0,0,0,.6),var(--glow);overflow:hidden">{win_hdr("Музыка",AP["music"])}
<div style="padding:18px"><div class="ch" style="height:200px;background:linear-gradient(135deg,var(--media),var(--bg))"></div><div style="font-weight:700;font-size:18px;margin-top:14px">Синтезатор 03</div><div style="color:var(--muted);font-size:14px">Альбом «Сигнал»</div><div class="sl" style="margin:20px 0 22px"><b style="width:35%"></b></div><div style="display:flex;justify-content:center;gap:14px"><span class="btn icon tile ch"><img class="ico" src="{SM["back"]}"></span><span class="btn p icon ch" style="width:56px;height:56px">❚❚</span><span class="btn icon tile ch"><img class="ico" src="{SM["back"]}" style="transform:scaleX(-1)"></span></div></div></div>
<div class="hi"></div></div>'''
def switcher(k):
    card=lambda title,ic,body,x,w=360: f'<div style="position:absolute;left:{x}px;top:150px;width:{w}px"><div style="display:flex;align-items:center;gap:10px;margin-bottom:12px"><img src="{ic}" style="width:32px;height:32px"><b style="font-size:16px">{title}</b></div><div class="chm" style="height:420px;background:var(--bg);overflow:hidden;box-shadow:inset 0 0 0 1px var(--line),0 24px 50px rgba(0,0,0,.5)"><div style="transform:scale(.5);transform-origin:0 0;width:200%;height:200%">{body}</div></div></div>'
    return f'''<div class="scr" style="width:{W}px;height:{H}px"><div class="wall"></div><div style="position:absolute;inset:0;background:var(--scrim)"></div>{sbar()}
<div style="position:absolute;left:0;right:0;top:76px;display:flex;justify-content:center">{search(400)}</div>
{card("Tracker · Terminal",AP["tracker"],f'<div style="display:flex;height:100%"><div style="width:62%;border-right:4px solid var(--accent)">{tracker_body(3,False)}</div><div style="flex:1">{term_body()}</div></div>',90,520)}
{card("Браузер",AP["browser"],f'<div style="padding:40px"><div class="ch" style="height:300px;background:var(--raised)"></div><div style="height:24px;background:var(--line);margin-top:40px;width:80%"></div><div style="height:24px;background:var(--line);margin-top:20px;width:60%"></div></div>',650)}
{card("Настройки",SY["settings"],tracker_body(2),1050)}
<div style="position:absolute;left:0;right:0;bottom:130px;text-align:center"><span class="btn tile ch" style="height:48px">Закрыть все</span></div>{dock(DOCK,run=('tracker','terminal','browser','settings'))}<div class="hi"></div></div>'''
def keyboard(w=W,term=True):
    rows=[list('йцукенгшщзхъ'),list('фывапролджэ'),['⇧']+list('ячсмитьбю')+['⌫']]
    keyw=(w-28-11*8)/12
    ex=''
    if term: ex='<div style="display:flex;gap:8px;margin-bottom:8px">'+''.join(f'<span class="key ch mono" style="height:44px;flex:1;font-size:15px;{"background:var(--pfill);color:var(--pink);box-shadow:inset 0 0 0 2px var(--pline);" if x=="Ctrl" else "background:var(--surface);"}">{x}</span>' for x in ['Esc','Tab','Ctrl','Alt','|','/','-','~','←','↑','↓','→'])+'</div>'
    r=''
    for i,row in enumerate(rows):
        r+='<div style="display:flex;gap:8px;justify-content:center;margin-bottom:8px">'+''.join(f'<span class="key ch" style="width:{keyw*(1.5 if c in "⇧⌫" else 1):.0f}px;{"background:var(--surface);color:var(--muted);" if c in "⇧⌫" else ""}">{c}</span>' for c in row)+'</div>'
    r+=f'<div style="display:flex;gap:8px"><span class="key ch" style="width:{keyw*1.5:.0f}px;font-size:15px;background:var(--surface)">?123</span><span class="key ch" style="width:{keyw:.0f}px;font-size:15px;background:var(--surface)">RU</span><span class="key ch" style="flex:1;font-size:14px;color:var(--muted)">пробел</span><span class="key ch" style="width:{keyw:.0f}px">.</span><span class="key ch" style="width:{keyw*2:.0f}px;font-size:16px;font-weight:700;background:var(--pfill);color:var(--pink);box-shadow:inset 0 0 0 2px var(--pline),var(--bev)">Ввод</span></div>'
    return f'<div style="position:absolute;left:0;right:0;bottom:0;padding:10px 14px 26px;background:var(--bg);border-top:1px solid var(--line)">{ex}{r}</div>'
def term_kb(k):
    return f'''<div class="scr" style="width:{W}px;height:{H}px">{sbar()}<div style="position:absolute;left:0;right:0;top:32px">{win_hdr("Terminal",SY["terminal"])}</div><div style="position:absolute;left:0;right:0;top:80px;height:300px">{term_body()}</div>{keyboard()}<div class="hi"></div></div>'''
def settings(k):
    side=''.join(f'<div class="row" style="border:0;min-height:56px;{"background:var(--raised);box-shadow:inset 3px 0 0 var(--accent);" if n=="Экран" else ""}"><img src="{SY[ic]}" style="width:28px;height:28px">{n}</div>' for ic,n in [('network','Сеть'),('sound','Звук'),('display','Экран'),('themes','Темы'),('keyboard','Ввод и жесты'),('security','Безопасность'),('safepoint','SafePoint'),('users','Пользователи'),('time','Дата и время')])
    sec=lambda t,rows: f'<div class="lbl" style="margin:22px 0 10px">{t}</div><div class="ch" style="background:var(--surface);box-shadow:var(--bev)">{rows}</div>'
    r=lambda a,b,c='': f'<div class="row" style="min-height:64px"><div><div>{a}</div>{f"<div class=s>{c}</div>" if c else ""}</div><div style="margin-left:auto">{b}</div></div>'
    seg='<div class="ch" style="display:flex;background:var(--raised);padding:4px;gap:4px">'+''.join(f'<span class="ch" style="height:40px;padding:0 18px;display:flex;align-items:center;font-weight:600;{"background:var(--pfill);color:var(--pink);box-shadow:inset 0 0 0 2px var(--pline);" if i==1 else ""}">{x}</span>' for i,x in enumerate(['Авто','Альбомная','Книжная']))+'</div>'
    body=sec('Яркость',f'<div class="row" style="min-height:76px;gap:18px"><img class="ico" src="{SY["display"]}"><div class="sl"><b style="width:62%"></b><i style="left:62%"></i></div></div>'+r('Автояркость','<span class="tog on"><i></i></span>','По датчику освещённости'))+sec('Ориентация',r('Поворот экрана',seg))+sec('Масштаб',r('Размер интерфейса','<span style="color:var(--muted)">125 %  ›</span>','Сенсорные цели не меньше 48 px')+r('Ночной режим','<span class="tog"><i></i></span>','Тёплые цвета после заката'))
    return f'''<div class="scr" style="width:{W}px;height:{H}px">{sbar()}<div style="position:absolute;top:32px;left:0;bottom:0;width:320px;background:var(--surface);border-right:1px solid var(--line)"><div style="height:64px;display:flex;align-items:center;padding:0 18px;font-size:24px;font-weight:700">Настройки</div><div style="padding:0 12px 12px">{search(296,"Поиск в настройках")}</div>{side}</div>
<div style="position:absolute;top:32px;left:320px;right:0;bottom:0;padding:0 48px"><div style="height:64px;display:flex;align-items:center;font-size:24px;font-weight:700">Экран</div>{body}</div><div class="hi"></div></div>'''
def editing(k):
    H1='<span style="position:relative;background:color-mix(in srgb,var(--signal) 35%,transparent)">'
    hs='<span style="position:absolute;left:-2px;top:-4px;width:3px;height:calc(100% + 8px);background:var(--signal)"></span><span style="position:absolute;left:-9px;top:-18px;width:16px;height:16px;background:var(--signal)"></span>'
    he='<span style="position:absolute;right:-2px;top:-4px;width:3px;height:calc(100% + 8px);background:var(--signal)"></span><span style="position:absolute;right:-9px;bottom:-18px;width:16px;height:16px;background:var(--signal)"></span>'
    txt=f'HeOS для планшетов строится на тех же темах, что и настольная версия. {H1}{hs}Сенсорные цели{he}</span> не меньше 48 px, жесты от краёв экрана и экранная клавиатура заменяют мышь и меню по правому клику.'
    bubble='<div class="ch" style="position:absolute;left:150px;top:196px;display:flex;background:var(--surface);box-shadow:inset 0 0 0 1px var(--line),0 12px 30px rgba(0,0,0,.5),var(--bev)">'+''.join(f'<span style="height:48px;padding:0 18px;display:flex;align-items:center;font-weight:600;border-right:1px solid var(--line)">{x}</span>' for x in ['Вырезать','Копировать','Вставить','Выделить всё'])+'<span style="height:48px;width:48px;display:flex;align-items:center;justify-content:center">⋯</span></div>'
    sheet_items=[('file','Открыть'),('folder','Открыть в новом окне'),('done','Переименовать'),('network','Отправить'),('trash','В корзину')]
    sheet='<div class="chm" style="position:absolute;right:40px;top:300px;width:340px;background:var(--surface);box-shadow:inset 0 0 0 1px var(--line),0 20px 40px rgba(0,0,0,.55),var(--bev);overflow:hidden">'+''.join(f'<div class="row" style="{"color:var(--error);border:0" if n=="В корзину" else ""}"><img class="ico" src="{SM[ic]}">{n}</div>' for ic,n in sheet_items)+'</div>'
    return f'''<div class="scr" style="width:{W}px;height:{H}px">{sbar()}<div style="position:absolute;left:0;right:0;top:32px">{win_hdr("Редактор",AP["editor"])}</div>
<div style="position:absolute;left:80px;top:250px;width:560px;font-size:22px;line-height:1.75">{txt}</div>{bubble}
<div class="ch" style="position:absolute;right:420px;top:330px;width:120px;padding:12px;text-align:center;box-shadow:inset 0 0 0 2px var(--accent),0 0 0 6px color-mix(in srgb,var(--accent) 25%,transparent)"><img src="{SM["file"]}" style="width:56px;height:56px"><div style="font-size:14px;margin-top:6px">отчёт.md</div></div>{sheet}
<div class="hi"></div></div>'''
# portrait
PW,PH=800,1280
def home_p(k):
    return f'''<div class="scr" style="width:{PW}px;height:{PH}px"><div class="wall" style="background-position:30% center"></div><div style="position:absolute;inset:0;background:var(--scrim);opacity:.45"></div>{sbar()}
<div style="position:absolute;left:0;right:0;top:70px;display:flex;justify-content:center">{search(560)}</div>
<div style="position:absolute;left:0;right:0;top:180px;display:flex;justify-content:center">{appgrid(4,APPS[:16],76,40,40)}</div>
<div style="position:absolute;left:0;right:0;bottom:130px">{dots()}</div>{dock(DOCK[:5],run=("tracker",))}<div class="hi"></div></div>'''
def tracker_p(k):
    sheet=f'<div class="chm" style="position:absolute;left:0;right:0;bottom:0;height:470px;background:var(--surface);box-shadow:inset 0 1px 0 var(--line),0 -20px 50px rgba(0,0,0,.5),var(--bev)"><div style="width:48px;height:5px;background:var(--muted);margin:12px auto 8px"></div><div style="display:flex;align-items:center;gap:14px;padding:10px 24px 18px"><img src="{SM["file"]}" style="width:56px;height:56px"><div><div style="font-size:19px;font-weight:700">отчёт.md</div><div style="color:var(--muted);font-size:14px">Документ · 24 КБ · сегодня 09:12</div></div></div>'+''.join(f'<div class="row" style="padding:0 24px;{"color:var(--error)" if n=="В корзину" else ""}"><img class="ico" src="{SM[ic]}">{n}</div>' for ic,n in [('file','Открыть'),('done','Переименовать'),('network','Отправить'),('folder','Переместить'),('trash','В корзину')])+'</div>'
    return f'''<div class="scr" style="width:{PW}px;height:{PH}px">{sbar()}<div style="position:absolute;left:0;right:0;top:32px;bottom:0">{tracker_body(3,False,sel=("отчёт.md",))}</div><div style="position:absolute;inset:0;background:var(--scrim);opacity:.6"></div>{sheet}<div class="hi"></div></div>'''
SCREENS={'01-lock':lock,'02-home':home,'03-quick-settings':qs,'04-app-switcher':switcher,'05-split-view':split,'06-terminal-keyboard':term_kb,'07-settings':settings,'08-text-editing':editing}
PSCREENS={'09-home-portrait':home_p,'10-tracker-portrait-sheet':tracker_p}
