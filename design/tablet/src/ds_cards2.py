exec(open('/home/claude/tablet/screens2.py').read())
import os
GF='<link href="https://fonts.googleapis.com/css2?family=Space+Grotesk:wght@500;600;700&family=Onest:wght@400;500;600;700&family=JetBrains+Mono:wght@400;700&display=swap" rel="stylesheet">'
cards=[('TabletStylus','Стилус: панель инструментов, лассо, кольцо наведения',stylus),('TabletStylusSettings','Настройки стилуса: рукописный ввод, кривая нажима',stylus_settings),('TabletKeyboardMouse','Режим клавиатуры и мыши: окна, указатель, компактное меню',kbmouse),('TabletShortcuts','Сочетания клавиш (удержание Super)',shortcuts)]
for name,sub,fn in cards:
    body=f'<div style="transform:scale(.75);transform-origin:0 0;width:1280px;height:800px">{fn("industrial-dark")}</div>'
    html=page(f'<div style="width:960px;height:600px;overflow:hidden">{body}</div>','industrial-dark',960,600).replace(FONTCSS,GF).replace(";--wp:url('"+WP['industrial-dark']+"')",";--wp:none")
    os.makedirs(f'/home/claude/ds3/components/{name}',exist_ok=True)
    open(f'/home/claude/ds3/components/{name}/preview.html','w').write(f'<!-- @dsCard group="Tablet" height=600 subtitle="{sub}" -->\n'+html)
    open(f'/home/claude/ds3/components/{name}/README.md','w').write(f'# {name}\n\n{sub}. Часть дизайна HeOS для планшетов. Полные экраны во всех темах — группа ассетов «Tablet», видео — «TabletMotion».\n')
print('ok')
