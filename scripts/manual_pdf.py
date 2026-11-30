#!/usr/bin/env python3
"""Prints the user manual to manual/manual.pdf: writes a print page (A4, cover, contents, one
chapter per page) from web/manual/index.html and prints it with headless Chrome.
Usage: scripts/manual_pdf.py [date]   e.g. scripts/manual_pdf.py "29 November 2026"
"""
import re,sys,os
root=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
W=open(root+'/web/manual/index.html',encoding='utf-8').read()
body=W[W.index('<section class="ch">'):W.index('<p class="man__end')]
body=body.replace(' loading="lazy"','')
intro=re.search(r'<h1 class="man__title">Using TellusHive</h1>\s*(<p>.*?</p>)',W,re.S).group(1)
note=re.search(r'(<div class="man__note">.*?</div>)',W,re.S).group(1)
chs=re.findall(r'<h2 class="ch-title" id="([^"]+)">([^<]+)</h2>',body)
toc=''.join(f'<li><a href="#{i}">{t}</a></li>' for i,t in chs)
ver=re.search(r'^version = "([^"]+)"',open(root+'/Cargo.toml',encoding='utf-8').read(),re.M).group(1)
import datetime, subprocess, tempfile, pathlib, shutil
_d=datetime.date.today()
# no %-d: Windows' strftime does not know it
date=sys.argv[1] if len(sys.argv)>1 else f"{_d.day} {_d:%B %Y}"
# file:///C:/… on Windows, file:///Users/… on macOS
uri=pathlib.Path(root).as_uri()
html=f'''<!doctype html><html lang="en"><head><meta charset="utf-8"><title>TellusHive user manual</title>
<base href="{uri}/web/manual/">
<link href="https://fonts.googleapis.com/css2?family=Inter:wght@400;600;700&family=JetBrains+Mono:wght@400&display=swap" rel="stylesheet">
<style>
@page {{ size:A4; margin:22mm 20mm 20mm 20mm;
  @top-right {{ content:"TellusHive {ver} \\00B7  User manual"; font:8.5pt Inter,sans-serif; color:#777; }}
  @bottom-center {{ content:counter(page); font:8.5pt Inter,sans-serif; color:#777; }} }}
@page cover {{ @top-right {{ content:none }} @bottom-center {{ content:none }} }}
body {{ font:10.5pt/1.62 Inter,sans-serif; color:#1d1d1f; margin:0; }}
.cover {{ page:cover; break-after:page; padding-top:8mm; }}
.cover img.icon {{ width:34mm; border-radius:6mm; }}
.cover h1 {{ font-size:36pt; line-height:1.05; margin:10mm 0 4mm; font-weight:700; color:#0f2a5c; }}
.cover .sub {{ font-size:14pt; margin:0 0 10mm; }}
.cover .ver {{ color:#666; font-size:10pt; margin-bottom:8mm; }}
.cover img.shot {{ width:100%; border:1px solid #ddd; border-radius:2mm; }}
h1.toc {{ font-size:22pt; color:#0f2a5c; margin:0 0 5mm; }}
ol.toc {{ list-style:none; padding-left:0; }} ol.toc li {{ margin:1.5mm 0; }}
.toc-page {{ break-after:page; }}
h2.ch-title {{ break-before:page; font-size:22pt; color:#0f2a5c; margin:0 0 5mm; line-height:1.2; }}
section.ch:first-of-type h2.ch-title {{ break-before:auto; }}
h3 {{ font-size:13.5pt; color:#0f2a5c; margin:7mm 0 2mm; break-after:avoid; }}
h4 {{ font-size:11pt; color:#0f2a5c; margin:5mm 0 1.5mm; break-after:avoid; }}
p {{ margin:0 0 3mm; }}
a {{ color:#2a6fd6; text-decoration:none; }}
code {{ font:9pt JetBrains Mono,monospace; background:#f2f2f4; padding:0.3mm 1mm; border-radius:1mm; }}
pre {{ background:#f5f5f7; padding:3mm 4mm; border-radius:1.5mm; white-space:pre-wrap; break-inside:avoid; }}
pre code {{ background:none; padding:0; font-size:8.5pt; }}
figure {{ margin:4mm 0 5mm; break-inside:avoid; }}
figure img {{ width:100%; border:1px solid #ddd; border-radius:1.5mm; }}
figcaption {{ font-size:9pt; color:#666; margin-top:1.5mm; }}
table {{ border-collapse:collapse; width:100%; font-size:9pt; margin:3mm 0 4mm; break-inside:auto; }}
th,td {{ border-bottom:1px solid #ddd; padding:1.5mm 2mm; text-align:left; vertical-align:top; }}
th {{ background:#f5f5f7; }}
tr {{ break-inside:avoid; }}
ul,ol {{ padding-left:6mm; margin:0 0 3mm; }} li {{ margin:0 0 1.5mm; }}
.man__note {{ background:#fdf6e3; border:1px solid #efdfb0; border-radius:1.5mm; padding:3mm 4mm; font-size:9.5pt; margin-top:6mm; }}
</style></head><body>
<div class="cover"><img class="icon" src="{uri}/brand/tellushive_icon_1024.png">
<h1>TellusHive<br>User manual</h1><p class="sub">An AI design team for civil engineers</p>
<p class="ver">Version {ver} &middot; {date} &middot; github.com/Sompote/TellusHive</p>
<img class="shot" src="images/bots-chat.webp"></div>
<div class="toc-page"><h1 class="toc">Contents</h1>{intro}<ol class="toc">{toc}</ol>{note}</div>
{body}</body></html>'''
tmp=os.path.join(tempfile.mkdtemp(),"manual_print.html")
open(tmp,'w',encoding='utf-8').write(html)
def find_chrome():
    if sys.platform=="darwin":
        return "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    if sys.platform=="win32":
        # Chrome, else Edge (the same engine, on every Windows 10 and 11)
        for base in [os.environ.get(k,"") for k in ("PROGRAMFILES","PROGRAMFILES(X86)","LOCALAPPDATA")]:
            for rel in (r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe"):
                if base and os.path.isfile(os.path.join(base,rel)):
                    return os.path.join(base,rel)
    return shutil.which("google-chrome") or shutil.which("chromium") or "google-chrome"
chrome=find_chrome()
subprocess.run([chrome,"--headless","--disable-gpu","--no-pdf-header-footer","--allow-file-access-from-files","--virtual-time-budget=15000",f"--print-to-pdf={root}/manual/manual.pdf",tmp],stderr=subprocess.DEVNULL,check=True)
from pypdf import PdfReader
print("manual.pdf", ver, len(PdfReader(root+"/manual/manual.pdf").pages), "pages")