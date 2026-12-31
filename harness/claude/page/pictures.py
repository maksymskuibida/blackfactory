"""Puts the picture files that lie beside an article into the page, so that it loads nothing. article.py calls it before it checks anything, so what is
checked is the page with its pictures.

Taken are <img src="shot.png"> and <source srcset="shot-dark.png"> of a <picture>. The file lies in the folder of the article or below it.
"""
import base64
import re
from html import escape, unescape
from urllib.parse import unquote

from build import IMAGES, refuse

MB = 1024 * 1024
# A published page may hold 16 MB, and a picture grows by a third when it goes in. A phone has to load all of it before it can be read.
ONE, ALL = 2 * MB, 8 * MB
# How the files of each kind begin, so that a file that no browser shows is found here and not by the reader.
BEGINS = {'image/png': rb'\x89PNG\r\n\x1a\n', 'image/jpeg': rb'\xff\xd8\xff', 'image/gif': rb'GIF8[79]a', 'image/webp': rb'RIFF.{4}WEBP', 'image/svg+xml': rb'(?s).{0,4096}?<svg[\s>]'}
SMALLER = 'Make it smaller: twice the width at which it is shown is enough, and a photo is smallest as jpg or webp.'
# The address in the tag, whatever stands around it.
NAMES = {'img': 'src', 'source': 'srcset'}


def size(n):
    return f'{n / MB:.1f} MB'


def data_of(name, folder, line):
    """The address with the picture in it, and how large the file is."""
    try:
        file = (folder / unquote(name)).resolve()
        there = file.is_file()
    except (OSError, ValueError):
        refuse(f'A picture has a name that no file can have: {name[:60]!r}', 'The page carries its pictures inside itself.', 'Give the name of a file in the folder of the article.', line)
    if folder not in file.parents:
        refuse(f'A picture lies outside the folder of the article: {name[:80]}', 'What goes into the page is only what lies beside it, so that no other file is published by mistake.', 'Copy the picture into the folder of the article, and name it from there.', line)
    kind = IMAGES.get(file.suffix.lower())
    if not kind:
        refuse(f'A picture is not a png, jpg, gif, webp or svg file: {name[:80]}', 'A page can only show these.', 'Save the picture in one of these forms.', line)
    if not there:
        refuse(f'A picture is not there: {name[:80]}', 'The page carries its pictures inside itself, and the reader would see an empty frame.', 'Put the file into the folder of the article, or correct the name.', line)
    held = file.stat().st_size
    if held > ONE:
        refuse(f'The picture {name[:80]} has {size(held)}, and one may have {size(ONE)}.', 'The whole page is loaded before it can be read, also on a phone.', SMALLER, line)
    try:
        data = file.read_bytes()
    except OSError as e:
        refuse(f'The picture {name[:80]} cannot be read: {e.strerror}', 'It goes into the page.', 'Make the file readable.', line)
    if not re.match(BEGINS[kind], data, re.S):
        refuse(f'The picture {name[:80]} is no {file.suffix.lower()[1:]} file, whatever its name says.', 'A browser would show an empty frame.', 'Save it again in the form that its name says.', line)
    return f'data:{kind};base64,' + base64.b64encode(data).decode('ascii'), held


def is_beside(address):
    """Whether an address could name a file beside the article: it names no other place, and holds nothing itself."""
    return bool(address) and not re.match(r'(?:[a-z][a-z0-9+.-]*:|//|/|#)', address, re.I)


def put_in(page, tags, folder):
    """The page with its pictures in it, how many there are and how large they are together. `tags`: each <img> and <source> as (name, line, where it begins, where it ends)."""
    held, total, places, done = {}, 0, 0, []
    for tag, line, start, end in tags:
        text = page[start:end]
        found = re.search(rf'(?<=[\s"\'/]){NAMES[tag]}\s*=\s*("[^"]*"|\'[^\']*\'|[^\s>]+)', text, re.I)
        address = unescape(found.group(1).strip('"\'')).strip() if found else ''
        if not is_beside(address):
            continue
        if tag == 'source' and re.search(r'[\s,]', address):
            refuse(f'A set of pictures names more than one: {address[:80]}', 'Each would go into the page, and the reader sees one.', 'Name one file in srcset, without a width behind it.', line)
        if address not in held:
            held[address], n = data_of(address, folder, line)
            total += n
        places += 1
        done.append((start + found.start(1), start + found.end(1), f'"{escape(held[address])}"'))
    # one that stands at two places goes in twice
    whole = sum(len(x) for _, _, x in done) * 3 // 4
    if whole > ALL:
        refuse(f'The pictures of the page have {size(whole)} together, and they may have {size(ALL)}.', 'The whole page is loaded before it can be read, also on a phone.', SMALLER + ' Or show fewer.')
    for start, end, new in sorted(done, reverse=True):
        page = page[:start] + new + page[end:]
    return page, places, whole
