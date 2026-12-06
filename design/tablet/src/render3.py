exec(open('/home/claude/tablet/screens2.py').read())
from playwright.sync_api import sync_playwright
O='/home/claude/tablet/out'
with sync_playwright() as p:
    b=p.chromium.launch(executable_path='/usr/bin/google-chrome',args=['--no-sandbox','--allow-file-access-from-files'])
    for k in TH:
        for name,fn in SCREENS2.items():
            html=page(fn(k),k,W,H); open(f'{O}/{name}-{k}.html','w').write(html)
            pg=b.new_page(viewport={'width':W,'height':H}); pg.goto(f'file://{O}/{name}-{k}.html'); pg.wait_for_timeout(250); pg.screenshot(path=f'{O}/{name}-{k}.png'); pg.close()
    b.close()
