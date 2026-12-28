"""Render a self-contained, offline preview of the actual review archive."""
from base64 import b64encode
from html import escape
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

launch = Path("target/launch")
with ZipFile(launch / "Review.zip") as review:
    with ZipFile(BytesIO(review.read("Aether-Isles.zip"))) as game:
        if game.namelist() != ["index.html"]:
            raise ValueError("Unexpected game contents")
        body = game.read("index.html")
        if body != (launch / "public/play.html").read_bytes():
            raise ValueError("Game differs from the staged demo")
    listing = review.read("listing.md").decode().strip().split("\n\n")

    def picture(name, label):
        encoded = b64encode(review.read(name + ".jpg")).decode()
        return f'<img alt="{label}" src="data:image/jpeg;base64,{encoded}">'

    cover = picture("cover", "Aether Isles cover")
    gallery = "".join(picture(name, caption) for name, caption in [
        ("plaza", "Meet your crew"), ("islands", "World map"), ("build", "Blueprint choices")
    ])


def block(text):
    if text.startswith("## "):
        return "<h2>" + escape(text[3:]) + "</h2>"
    if text.startswith("1. "):
        return "<ol>" + "".join("<li>" + escape(line.split(". ", 1)[1]) + "</li>"
                                 for line in text.splitlines()) + "</ol>"
    return "<p>" + escape(text) + "</p>"


title = escape(listing[0].removeprefix("# "))
page = f"""<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} • Local review</title>
<style>
*{{box-sizing:border-box}}
body{{background:#0b1021;color:#e2ebff;font:17px/1.55 system-ui;margin:0}}
main{{width:min(92%,1130px);margin:3rem auto}}
header,.grid{{display:grid;grid-template-columns:1fr 1fr;gap:2.4rem;align-items:center}}
img{{width:100%;border-radius:12px;display:block}}
h1,h2{{color:white;letter-spacing:-.045em;line-height:1.15}}
h1{{font-size:clamp(38px,5vw,72px);margin:.4em 0}}
small{{color:#84f5df;font-size:.8rem;font-weight:700;letter-spacing:.14em;text-transform:uppercase}}
button{{border-radius:10px;background:#84f5df;color:#081526;padding:.75em 1.2em;font:inherit;font-weight:700;border:none;cursor:pointer}}
.grid{{align-items:start;margin:2rem 0}}
aside img{{margin:1.3rem 0}}
iframe{{height:85vh;width:100%;border:1px solid #394158;margin-top:1rem;border-radius:14px}}
@media(max-width:800px){{header,.grid{{display:block}}header img{{margin-bottom:1.5rem}}}}
</style>
<main>
<header>{cover}<div><small>Local review • Free browser demo</small>
<h1>{title}</h1>{block(listing[1])}
<button id="play" aria-expanded="false" aria-controls="game">Play the review copy</button>
</div></header>
<iframe hidden id="game" title="Aether Isles" sandbox="allow-scripts allow-pointer-lock" allowfullscreen></iframe>
<div class="grid"><article>{''.join(map(block,listing[2:]))}</article><aside>{gallery}</aside></div>
</main>
<script>
const play=document.getElementById('play'), game=document.getElementById('game')
play.onclick=()=>{{
  game.hidden=!game.hidden
  if(game.hidden) game.removeAttribute('srcdoc')
  else game.srcdoc=new TextDecoder().decode(Uint8Array.from(atob('{b64encode(body).decode()}'),c=>c.charCodeAt(0)))
  play.setAttribute('aria-expanded',String(!game.hidden))
  play.textContent=game.hidden?'Play the review copy':'Close and reset game'
  if(!game.hidden) game.scrollIntoView({{block:'center'}})
}}
</script>
</html>"""
(launch / "Review.html").write_text(page)
