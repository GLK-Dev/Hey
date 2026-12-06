exec(open('/home/claude/tablet/kit.py').read())
import os
GF='<link rel="preconnect" href="https://fonts.googleapis.com"><link href="https://fonts.googleapis.com/css2?family=Space+Grotesk:wght@500;600;700&family=Onest:wght@400;500;600;700&family=JetBrains+Mono:wght@400;700&display=swap" rel="stylesheet">'
got=[]
def sec(t,body,w=None): got.append((t,body)); return ''
kit('industrial-dark')
M={'Сенсорные цели':('TouchTargets','Размеры сенсорных целей: минимум 48 px'),'Кнопки 48 и 56 px':('TouchButton','Кнопки планшета 48 и 56 px, состояния'),
 'Переключатели, ползунок, сегменты, чипы, шаг':('TouchControls','Переключатели, ползунок, сегменты, чипы, шаг'),'Поля ввода 52 px':('TouchField','Поля ввода 52 px'),
 'Строки списка 64 и 72 px, свайп, выбор':('SwipeRow','Строки списка: свайп и режим выбора'),'Нижний лист и лист действий':('BottomSheet','Нижний лист и лист действий'),
 'Навигация: вкладки, страницы, обновление, индикатор дома':('TabletNav','Нижние вкладки, страницы, обновление, индикатор дома'),'Статус-бар':('StatusBar','Статус-бар планшета'),
 'Плитки быстрых настроек':('QuickTile','Плитки быстрых настроек'),'Док':('Dock','Док планшета'),'Экранная клавиатура со строкой Terminal':('OnScreenKeyboard','Экранная клавиатура со строкой Terminal'),
 'Маркеры выделения и меню правки':('SelectionHandles','Маркеры выделения и меню правки')}
cards=[(M[t][0],M[t][1],f'<div class="ch" style="background:var(--surface);padding:24px;box-shadow:var(--bev)">{b}</div>') for t,b in got]
cards.append(('TabletGestures','Жесты планшета и пороги распознавания',gestures('industrial-dark')))
cards.append(('TabletFoundations','Размеры, точки перелома, шрифт и движение планшета',foundations('industrial-dark')))
cards.append(('TabletSplitView','Разделение экрана и плавающее окно',f'<div style="transform:scale(.75);transform-origin:0 0;width:1280px;height:800px">{split("industrial-dark")}</div>'))
cards.append(('TabletQuickSettings','Шторка: уведомления и быстрые настройки',f'<div style="transform:scale(.75);transform-origin:0 0;width:1280px;height:800px">{qs("industrial-dark").replace("<div class=\"wall\"></div>","")}</div>'))
from playwright.sync_api import sync_playwright
OUT='/home/claude/ds3/components'
with sync_playwright() as p:
    b=p.chromium.launch(executable_path='/usr/bin/google-chrome',args=['--no-sandbox','--allow-file-access-from-files'])
    for name,sub,body in cards:
        w=1280 if name.startswith('Tablet') and name not in ('TabletNav',) else 760
        if name in ('TabletSplitView','TabletQuickSettings'): w=960
        inner=f'<div style="padding:{0 if name in ("TabletGestures","TabletFoundations") else 24}px;width:{w}px">{body}</div>'
        html=page(inner,'industrial-dark',w+(0 if name in ("TabletGestures","TabletFoundations") else 48),100).replace(FONTCSS,GF).replace('height:100px','min-height:100px')
        html=html.replace(";--wp:url('"+WP['industrial-dark']+"')",";--wp:none")
        pg=b.new_page(viewport={'width':w+48,'height':600}); pg.set_content(html); pg.wait_for_timeout(500)
        h=pg.evaluate('document.body.scrollHeight'); h=min(h,600) if name in ('TabletSplitView','TabletQuickSettings') else h
        if name in ('TabletSplitView','TabletQuickSettings'): h=600
        os.makedirs(f'{OUT}/{name}',exist_ok=True)
        open(f'{OUT}/{name}/preview.html','w').write(f'<!-- @dsCard group="Tablet" height={h} subtitle="{sub}" -->\n'+html)
        open(f'{OUT}/{name}/README.md','w').write(f'# {name}\n\n{sub}. Часть дизайна HeOS для планшетов: все три темы используют одни размеры, меняются цвета, срезы и движение (см. `tokens.css`, раздел «Планшет»). Полные экраны — группа ассетов «Tablet».\n')
        pg.screenshot(path=f'/tmp/card_{name}.png',full_page=True); pg.close(); print(name,h)
    b.close()
