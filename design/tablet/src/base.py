import base64,os,re
D='/mnt/attach/outputs/design'
exec(open('/home/claude/sys/exphelp.py').read())   # FONTCSS
def uri(p):
    return 'data:image/svg+xml;base64,'+base64.b64encode(open(p,'rb').read()).decode()
AP={n:uri(f'{D}/icons/apps/{n}.svg') for n in ['tracker','browser','editor','games','market','music','viewer','apus-studio','nvcontrol','deskbar']}
SY={n:uri(f'{D}/icons/system/{n}.svg') for n in ['terminal','settings','themes','system-monitor','safepoint','sound','network','display','keyboard','packages','security','users','time','folder','disk','trash','search','tortor','computer']}
SM={n:uri(f'{D}/icons/small/{n}-24.svg')+'#sm' for n in ['back','close','disk','done','file','folder','home','network','search','settings','trash','warning']}
WP={'industrial-dark':f'file://{D}/wallpapers/industrial-dark-1920x1080.png','night-ops':f'file://{D}/wallpapers/night-ops-1920x1080.png','zeta':f'file://{D}/wallpapers/zeta-remastered-1920x1080.png'}
TH={
'industrial-dark':dict(bg='#14161B',surface='#181A20',raised='#20232B',line='#2C303A',ink='#F2F4F8',muted='#9AA3B2',accent='#F5A623',aink='#14161B',signal='#00E5FF',success='#00FF66',error='#FF3366',media='#B026FF',
   ch='8px',chm='16px',bev='none',smf='none',pfill='#F5A623',pink='#14161B',pline='transparent',scrim='rgba(11,12,16,.72)',glow='none',name='Industrial Dark',mono='#0E0F13'),
'night-ops':dict(bg='#0E1210',surface='#141916',raised='#1B221D',line='#243028',ink='#E6F2E9',muted='#8FA394',accent='#00FF66',aink='#0E1210',signal='#00E5FF',success='#7CFFB0',error='#FF4D6D',media='#C77DFF',
   ch='8px',chm='16px',bev='none',smf='hue-rotate(105deg) saturate(1.4)',pfill='#0F3D24',pink='#00FF66',pline='#00FF66',scrim='rgba(4,8,6,.78)',glow='0 0 10px rgba(0,255,102,.35)',name='Night Ops',mono='#080B09'),
'zeta':dict(bg='#2A323D',surface='#343E4B',raised='#3E4958',line='#4A5666',ink='#F2F5F9',muted='#B4C0CE',accent='#FFCC00',aink='#1E242C',signal='#98B4D1',success='#5BE37D',error='#FF7070',media='#C79BFF',
   ch='0px',chm='0px',bev='inset 1px 1px 0 #6B7887, inset -1px -1px 0 #151A20',smf='hue-rotate(12deg) saturate(1.2)',pfill='#FFCC00',pink='#1E242C',pline='transparent',scrim='rgba(20,26,34,.7)',glow='none',name='ZETA Remastered',mono='#161B22'),
}
def vars_css(k):
    t=TH[k]; return ';'.join(f'--{a}:{b}' for a,b in t.items() if a!='name')+f";--wp:url('{WP[k]}')"
CSS='''
*{box-sizing:border-box;margin:0;padding:0}
body{background:#08090C;font-family:"Space Grotesk","Onest",system-ui,sans-serif;color:var(--ink)}
img[src$="#sm"]{filter:var(--smf)}
.mono{font-family:"JetBrains Mono",monospace}
.ch{clip-path:polygon(var(--ch) 0,100% 0,100% calc(100% - var(--ch)),calc(100% - var(--ch)) 100%,0 100%,0 var(--ch))}
.chm{clip-path:polygon(var(--chm) 0,100% 0,100% calc(100% - var(--chm)),calc(100% - var(--chm)) 100%,0 100%,0 var(--chm))}
.chr{clip-path:polygon(0 0,calc(100% - var(--ch)) 0,100% var(--ch),100% 100%,0 100%)}
.bev{box-shadow:var(--bev)}
.scr{position:relative;overflow:hidden;background:var(--bg)}
.wall{position:absolute;inset:0;background:var(--wp) center/cover}
/* status bar */
.sb{position:absolute;left:0;right:0;top:0;height:32px;display:flex;align-items:center;padding:0 20px;font-size:14px;font-weight:600;gap:14px;z-index:5}
.sb .r{margin-left:auto;display:flex;gap:12px;align-items:center}
.bat{width:26px;height:12px;border:2px solid currentColor;position:relative}
.bat:after{content:"";position:absolute;right:-5px;top:2px;width:3px;height:4px;background:currentColor}
.bat i{position:absolute;left:1px;top:1px;bottom:1px;width:70%;background:var(--accent)}
.sig{display:flex;gap:2px;align-items:flex-end;height:12px}.sig i{width:3px;background:currentColor}
/* home indicator */
.hi{position:absolute;left:50%;bottom:8px;width:140px;height:5px;margin-left:-70px;background:var(--ink);opacity:.85;z-index:6}
/* buttons */
.btn{display:inline-flex;align-items:center;justify-content:center;gap:8px;height:48px;padding:0 22px;font-weight:700;font-size:16px;border:0;background:var(--raised);color:var(--ink)}
.btn.p{background:var(--pfill);color:var(--pink);box-shadow:inset 0 0 0 2px var(--pline),var(--bev)}
.btn.lg{height:56px;font-size:17px;padding:0 28px}
.btn.icon{width:48px;padding:0}
.ico{width:24px;height:24px;display:block}
.lbl{font-size:12px;letter-spacing:.08em;text-transform:uppercase;color:var(--muted);font-weight:600}
.tile{background:var(--raised);box-shadow:var(--bev)}
.dock{position:absolute;left:50%;transform:translateX(-50%);bottom:22px;display:flex;gap:14px;padding:12px 16px;background:color-mix(in srgb,var(--surface) 88%,transparent);box-shadow:inset 0 0 0 1px var(--line),var(--bev);z-index:4}
.dock img{width:56px;height:56px;display:block}
.dock .run{position:relative}.dock .run:after{content:"";position:absolute;left:50%;bottom:-8px;width:16px;height:3px;margin-left:-8px;background:var(--accent);box-shadow:var(--glow)}
.sep{width:1px;background:var(--line);margin:4px 2px}
.tog{display:inline-block;vertical-align:middle;width:52px;height:32px;background:var(--line);position:relative;flex:none}
.tog i{position:absolute;top:4px;left:4px;width:24px;height:24px;background:var(--muted)}
.tog.on{background:var(--pfill);box-shadow:inset 0 0 0 2px var(--pline)}.tog.on i{left:24px;background:var(--pink)}
.sl{height:8px;background:var(--line);position:relative;flex:1}
.sl b{position:absolute;left:0;top:0;bottom:0;background:var(--accent)}
.sl i{position:absolute;top:-12px;width:32px;height:32px;margin-left:-16px;background:var(--ink);box-shadow:0 0 0 3px var(--accent)}
.row{display:flex;align-items:center;gap:14px;min-height:56px;padding:0 18px;border-bottom:1px solid var(--line);font-size:16px}
.row .s{font-size:13px;color:var(--muted)}
.key{display:flex;align-items:center;justify-content:center;background:var(--raised);color:var(--ink);font-size:20px;height:52px;box-shadow:var(--bev)}
'''
def page(inner,k,w,h,extra=''):
    return f'<!doctype html><html lang="ru"><head><meta charset="utf-8">{FONTCSS}<style>{CSS}{extra}</style></head><body style="{vars_css(k)};width:{w}px;height:{h}px">{inner}</body></html>'
def sbar(t='09:41',dark=False,date='Чт 4 дек'):
    col='color:var(--ink)'
    return f'<div class="sb" style="{col}"><span>{t}</span><span style="color:var(--muted);font-weight:500">{date}</span><div class="r"><span class="sig"><i style="height:4px"></i><i style="height:7px"></i><i style="height:10px"></i><i style="height:12px;opacity:.4"></i></span><img class="ico" style="width:18px;height:18px" src="{SM["network"]}"><span style="font-size:13px">82%</span><span class="bat"><i></i></span></div></div>'
