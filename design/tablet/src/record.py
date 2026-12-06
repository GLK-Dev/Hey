import sys,os,shutil,subprocess
exec(open('/home/claude/tablet/anim.py').read())
from playwright.sync_api import sync_playwright
O='/home/claude/tablet/motion'; os.makedirs(O,exist_ok=True)
only=[a for a in sys.argv[1:] if not a.startswith('-')]; themes=[a[1:] for a in sys.argv[1:] if a.startswith('-')] or list(TH)
fps=30
with sync_playwright() as p:
    b=p.chromium.launch(executable_path='/usr/bin/google-chrome',args=['--no-sandbox','--allow-file-access-from-files'])
    for name,(fn,dur,w,h) in CL.items():
        if only and name not in only: continue
        for k in (themes if name!='16-themes-sheet' else ['industrial-dark']):
            body,css=fn(k)
            html=page(f'<div class="scr" style="width:{w}px;height:{h}px">{body}</div>',k,w,h,css+TAP+NOTEXT)
            open('/tmp/_an.html','w').write(html)
            pg=b.new_page(viewport={'width':w,'height':h}); pg.goto('file:///tmp/_an.html'); pg.wait_for_timeout(500)
            fd=f'/tmp/af_{name}_{k}'; shutil.rmtree(fd,ignore_errors=True); os.makedirs(fd)
            n=int(round(dur*fps))
            for i in range(n):
                pg.evaluate("t=>document.getAnimations().forEach(a=>{a.pause();a.currentTime=t})",i*1000/fps)
                pg.screenshot(path=f'{fd}/{i:04d}.png')
            pg.close()
            base=f'{O}/tablet-{name[3:]}' + ('' if name=='16-themes-sheet' else f'-{k}')
            subprocess.run(['ffmpeg','-y','-loglevel','error','-framerate',str(fps),'-i',f'{fd}/%04d.png','-c:v','libx264','-preset','veryfast','-crf','20','-pix_fmt','yuv420p','-movflags','+faststart',base+'.mp4'],check=True)
            subprocess.run(['ffmpeg','-y','-loglevel','error','-framerate',str(fps),'-i',f'{fd}/%04d.png','-vf','fps=20,scale=480:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=96[p];[b][p]paletteuse=dither=bayer','-loop','0',base+'.gif'],check=True)
            shutil.rmtree(fd)
            print(base,flush=True)
    b.close()
