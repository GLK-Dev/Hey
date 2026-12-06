import sys
exec(open('/home/claude/tablet/screens.py').read())
from playwright.sync_api import sync_playwright
O='/home/claude/tablet/out'
only=sys.argv[1:]
with sync_playwright() as p:
    b=p.chromium.launch(executable_path='/usr/bin/google-chrome',args=['--no-sandbox','--allow-file-access-from-files'])
    for k in TH:
        for name,fn in list(SCREENS.items())+list(PSCREENS.items()):
            if only and name not in only: continue
            w,h=(W,H) if name in SCREENS else (PW,PH)
            html=page(fn(k),k,w,h); open(f'{O}/{name}-{k}.html','w').write(html)
            pg=b.new_page(viewport={'width':w,'height':h}); pg.goto(f'file://{O}/{name}-{k}.html'); pg.wait_for_timeout(250); pg.screenshot(path=f'{O}/{name}-{k}.png'); pg.close()
    b.close()
