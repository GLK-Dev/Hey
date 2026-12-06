exec(open('/home/claude/tablet/kit.py').read())
from playwright.sync_api import sync_playwright
O='/home/claude/tablet/out'
with sync_playwright() as p:
    b=p.chromium.launch(executable_path='/usr/bin/google-chrome',args=['--no-sandbox','--allow-file-access-from-files'])
    for k in TH:
        for name,fn in BOARDS.items():
            if name=='00-foundations' and k!='industrial-dark': continue
            html=page(fn(k),k,1280,100).replace('height:100px','min-height:100px'); open(f'{O}/{name}-{k}.html','w').write(html)
            pg=b.new_page(viewport={'width':1280,'height':800}); pg.goto(f'file://{O}/{name}-{k}.html'); pg.wait_for_timeout(250); pg.screenshot(path=f'{O}/{name}-{k}.png',full_page=True); pg.close()
    b.close()
