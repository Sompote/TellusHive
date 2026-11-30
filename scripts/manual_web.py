#!/usr/bin/env python3
"""Builds web/manual/index.html (one page with a contents rail) from the Markdown chapters in
manual/, copies the images and manual/manual.pdf beside it as TellusHive-manual-<version>.pdf.
The version comes from Cargo.toml, the page count and size from the PDF. Run it before and after
scripts/manual_pdf.py: the PDF is printed from this page, and this page then names its pages.
Needs: pip install markdown pypdf
"""
import markdown, re, os, html, shutil, glob
REPO=os.path.dirname(os.path.dirname(os.path.abspath(__file__))); MAN=REPO+"/manual"; OUT=REPO+"/web/manual"
os.makedirs(OUT+"/images",exist_ok=True)
for f in os.listdir(MAN+"/images"): shutil.copy(MAN+"/images/"+f, OUT+"/images/"+f)
VER=re.search(r'^version = "([^"]+)"',open(REPO+"/Cargo.toml",encoding="utf-8").read(),re.M).group(1)
PDF=f"TellusHive-manual-{VER}.pdf"
PAGES,SIZE="",""
if os.path.isfile(MAN+"/manual.pdf"):
    for old in glob.glob(OUT+"/TellusHive-manual-*.pdf"):
        if not old.endswith(PDF): os.remove(old)
    shutil.copy(MAN+"/manual.pdf", OUT+"/"+PDF)
    from pypdf import PdfReader
    PAGES=f"{len(PdfReader(MAN+'/manual.pdf').pages)} pages"
    SIZE=f"{os.path.getsize(MAN+'/manual.pdf')/1e6:.1f} MB"
files=["01-getting-started.md","02-bots.md","03-teams-and-agents.md","04-projects.md","05-standards-library.md","06-plugins-and-mcp.md","07-models-and-providers.md","08-skills-and-general.md","09-cloud-and-iphone.md","10-command-line-and-troubleshooting.md"]
slug=lambda t: re.sub(r'[^a-z0-9]+','-',t.lower()).strip('-')
anchor={}
for f in files:
    anchor[f]=slug(open(MAN+"/"+f,encoding="utf-8").readline().lstrip("# ").strip())
def fix_links(s):
    def rep(m):
        label,target=m.group(1),m.group(2)
        if target.startswith("images/"): return m.group(0)
        if target in anchor: return f"[{label}](#{anchor[target]})"
        if target=="README.md": return f"[{label}](#top)"
        if target.startswith("../"): return f"[{label}](https://github.com/Sompote/TellusHive/blob/main/{target[3:]})"
        return m.group(0)
    return re.sub(r'(?<!!)\[([^\]]+)\]\(([^)]+)\)',rep,s)
def to_html(md, sec):
    h=markdown.markdown(fix_links(md),extensions=["tables","fenced_code"])
    def fig(m):
        return f'<figure><img src="images/{m.group(2)}" alt="{m.group(1)}" loading="lazy" decoding="async"><figcaption>{m.group(1)}</figcaption></figure>'
    h=re.sub(r'<img alt="([^"]*)" src="images/([^"]+)" />',fig,h)
    h=re.sub(r'<p>(<figure>.*?</figure>)</p>',r'\1',h,flags=re.S)
    # chapter title gets the anchor, section headings get their own ids
    h=re.sub(r'<h1>(.*?)</h1>',lambda m:f'<h2 class="ch-title" id="{sec}">{m.group(1)}</h2>',h,count=1)
    h=re.sub(r'<h2>(.*?)</h2>',lambda m:f'<h3 id="{sec}--{slug(re.sub("<[^>]+>","",m.group(1)))}">{m.group(1)}</h3>',h)
    h=h.replace('<table>','<div class="tbl"><table>').replace('</table>','</table></div>')
    return h
intro=open(MAN+"/README.md",encoding="utf-8").read()
intro_body=intro.split("## Chapters")[0].split("\n",1)[1].replace("![The Bots workspace, with four bots in the rail and a chat with the bot Arun](images/bots-chat.webp)","")
before=intro.split("## Before you rely on a result")[1]
toc="";body=""
for f in files:
    md=open(MAN+"/"+f,encoding="utf-8").read(); title=md.splitlines()[0].lstrip("# ").strip(); sec=anchor[f]
    subs=re.findall(r'^## (.+)$',md,flags=re.M)
    toc+=f'<li><a href="#{sec}">{html.escape(title)}</a><ol>'+"".join(f'<li><a href="#{sec}--{slug(s)}">{html.escape(s)}</a></li>' for s in subs)+'</ol></li>'
    body+=f'<section class="ch">{to_html(md,sec)}</section>'
page=f'''<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>User manual · TellusHive</title>
  <meta name="description" content="How to use TellusHive {VER}: bots, teams and agents, projects, the standards library, plugins and MCP, models and providers, and troubleshooting.">
  <link rel="icon" href="../assets/icon.png">
  <link rel="preconnect" href="https://fonts.googleapis.com">
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
  <link href="https://fonts.googleapis.com/css2?family=Inter+Tight:wght@400;500;600&family=Instrument+Serif:ital@0;1&family=JetBrains+Mono:wght@400;500&family=Noto+Sans+Thai:wght@400;500&display=swap" rel="stylesheet">
  <link rel="stylesheet" href="../styles.css">
  <link rel="stylesheet" href="manual.css">
</head>
<body>
  <a class="skip" href="#main">Skip to content</a>
  <header class="bar" id="top">
    <a class="bar__brand link" href="../" aria-label="TellusHive home">
      <img src="../assets/icon.png" alt="" width="28" height="28">
      <span>TellusHive</span>
    </a>
    <nav class="bar__nav" aria-label="Site">
      <a class="link" href="../#bots">Bots</a>
      <a class="link" href="../#download">Download</a>
      <a class="link" href="{PDF}">PDF</a>
      <a class="link" href="https://github.com/Sompote/TellusHive">GitHub</a>
    </nav>
  </header>
  <div class="man">
    <aside class="man__toc" aria-label="Contents">
      <p class="eyebrow mono">Contents</p>
      <ol>{toc}</ol>
    </aside>
    <main id="main" class="man__body">
      <p class="eyebrow mono">User manual &middot; Version {VER}</p>
      <h1 class="man__title">Using TellusHive</h1>
      {markdown.markdown(fix_links(intro_body))}
      <p class="man__pdf"><a class="btn btn--primary" href="{PDF}" download>Download the manual as PDF</a> <span class="muted mono">{PAGES} &middot; {SIZE}</span></p>
      <details class="man__mtoc"><summary>Contents</summary><ol>{toc}</ol></details>
      <div class="man__note"><strong>Before you rely on a result.</strong> {markdown.markdown(fix_links(before.strip()))[3:-4]}</div>
      {body}
      <p class="man__end mono"><a class="link" href="#top">Back to the top</a> &middot; <a class="link" href="../">TellusHive home</a></p>
    </main>
  </div>
</body>
</html>
'''
open(OUT+"/index.html","w",encoding="utf-8",newline="\n").write(page)

print("web manual", VER, PAGES, SIZE)
