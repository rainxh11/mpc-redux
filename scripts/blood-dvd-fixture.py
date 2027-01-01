"""Regenerate the synthetic DVD menu fixture. Ordinary tests only unpack it.

Use the same local FFmpeg and Ubuntu dvdauthor tools as check-dvd.py.
Only generated solid colors and silence are authored. No drive is opened.
"""
from pathlib import Path
import runpy
import struct
import subprocess
import tempfile
import zlib

root = Path(__file__).resolve().parents[1]
target = root / "crates/blood-ui/tests/fixtures/dvd-menu.zlib"
tool = runpy.run_path(str(root / "scripts/check-dvd.py"))["tool"]


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-filter_threads", "1",
                    "-f", "lavfi", "-i", *args], check=True)


def build(folder, links=False):
    ffmpeg("color=blue:s=720x576:r=25:d=2", "-target", "pal-dvd", "-aspect", "4:3",
           "-an", "-g", "12", "-bf", "2", "-threads", "1", folder / "menu.mpg")
    title = folder / "title.mpg"
    ffmpeg("color=red:s=720x576:r=25:d=2", "-f", "lavfi", "-i",
           "anullsrc=r=48000:cl=stereo:d=2", "-map", "0:v", "-map", "1:a", "-map", "1:a",
           "-target", "pal-dvd", "-aspect", "4:3", "-c:a", "ac3", "-ac:a:1", "1",
           "-b:a", "192k", "-g", "12", "-bf", "2", "-threads", "1", title)
    # Both pictures extend below NTSC's last line. Decoding their rectangles
    # and colors requires the actual PAL title PGC and its palette.
    for i, color in enumerate(("yellow", "cyan")):
        ffmpeg(f"color={color}:size=96x32,format=rgb24", "-frames:v", "1", folder / f"{i}.png")
        (folder / "sub.xml").write_text(
            '<subpictures><stream><spu start="00:00:00.20" end="00:00:01.80" '
            f'image="{i}.png" xoffset="{166+i*232}" yoffset="490" /></stream></subpictures>')
        dest = folder / f"sub{i}.mpg"
        with title.open("rb") as src, dest.open("wb") as out:
            tool(folder, "spumux", "-s", str(i), "sub.xml", stdin=src, stdout=out)
        title = dest
    ffmpeg("color=black:s=720x576,format=rgb24,drawbox=80:90:180:60:yellow:t=fill,"
           "drawbox=80:180:180:60:yellow:t=fill", "-frames:v", "1", folder / "mask.png")
    (folder / "menu.xml").write_text(
        '<subpictures><stream><spu start="00:00:00.00" force="yes" transparent="black" '
        'highlight="mask.png" select="mask.png">'
        '<button name="play" x0="80" x1="260" y0="90" y1="150" down="other"/>'
        '<button name="other" x0="80" x1="260" y0="180" y1="240" up="play"/>'
        '</spu></stream></subpictures>')
    with (folder / "menu.mpg").open("rb") as src, (folder / "buttons.mpg").open("wb") as out:
        tool(folder, "spumux", "menu.xml", stdin=src, stdout=out)
    if links:
        # Start through the first-play command, follow a precommand chain
        # and use an authored two-program menu. Its postcommand loops to
        # cell 1, with the first button highlighted.
        vmgm = (
            '<fpc>jump menu entry title;</fpc><menus lang="en">'
            '<pgc entry="title"><pre>jump pgc 2;</pre><vob file="buttons.mpg"/>'
            '<button name="play">jump title 1;</button><button name="other">jump pgc 2;</button></pgc>'
            '<pgc><pre>button = 2048; jump pgc 3;</pre><vob file="buttons.mpg"/>'
            '<button name="play">jump pgc 3;</button><button name="other">jump pgc 1;</button></pgc>'
            '<pgc><pre>button = 2048; jump program 2;</pre><vob file="buttons.mpg" chapters="0,1"/>'
            '<button name="play">jump program 2;</button><button name="other">jump cell 1;</button>'
            '<post>button = 1024; jump cell 1;</post></pgc></menus>')
    else:
        vmgm = (
            '<menus lang="en"><pgc entry="title"><vob file="buttons.mpg" pause="inf"/>'
            '<button name="play">jump title 1;</button>'
            '<button name="other">jump titleset 1 menu entry root;</button></pgc></menus>')
    (folder / "disc.xml").write_text(
        f'<dvdauthor dest="disc" format="pal"><vmgm>{vmgm}</vmgm>'
        '<titleset><menus lang="en"><pgc entry="root"><vob file="buttons.mpg" pause="inf"/>'
        '<button name="play">jump title 1;</button><button name="other">resume;</button>'
        '</pgc></menus><titles><video format="pal" aspect="4:3"/>'
        '<audio format="ac3" lang="en"/><audio format="ac3" lang="fr"/>'
        '<subpicture lang="en"/><subpicture lang="fr"/>'
        '<pgc><vob file="sub1.mpg"/><post>exit;</post>'
        '</pgc></titles></titleset></dvdauthor>')
    tool(folder, "dvdauthor", "-x", "disc.xml")
    result = bytearray()
    for name in ("VIDEO_TS.IFO", "VIDEO_TS.VOB", "VTS_01_0.IFO", "VTS_01_0.VOB", "VTS_01_1.VOB"):
        blob = (folder / "disc/VIDEO_TS" / name).read_bytes()
        result.extend(struct.pack("<I", len(blob)))
        result.extend(blob)
    assert len(result) < 2**20
    target.parent.mkdir(parents=True, exist_ok=True)
    output = target.with_name("dvd-links.zlib") if links else target
    output.write_bytes(zlib.compress(result, 9))
    print(f"Wrote {output} ({output.stat().st_size} bytes)")


if __name__ == "__main__":
    for links in (False, True):
        with tempfile.TemporaryDirectory(dir=root / ".cache", prefix="blood-dvd-") as tmp:
            build(Path(tmp), links)
