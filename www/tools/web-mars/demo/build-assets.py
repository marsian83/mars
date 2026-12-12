import hashlib
import json
import os
import re
import shutil
import sys

from PIL import Image

demo_dir, page_dir = sys.argv[1:3]
fs = os.path.join(page_dir, 'fs', 'demo')


def load(name):
    return json.load(open(os.path.join(demo_dir, name)))


def fresh(path):
    shutil.rmtree(path, ignore_errors=True)
    os.makedirs(path)


def picture(src, dest, longest, kind):
    with Image.open(src) as im:
        im.load()
        if kind == 'png':
            im = im.convert('RGBA')
        else:
            im = im.convert('RGB')
        im.thumbnail((longest, longest), Image.LANCZOS)
        if kind == 'png':
            im.save(dest, 'PNG', optimize=True)
        else:
            im.save(dest, 'JPEG', quality=80, optimize=True, progressive=True)


icon_dir = os.path.join(fs, 'store', 'icons')
shot_dir = os.path.join(fs, 'store', 'shots')
fresh(icon_dir)
fresh(shot_dir)

store = load('store-state.json')
shots_found = load('shots-found.json')
icons = {}


def icon_of(url):
    if not url or not url.startswith('file://'):
        return url
    src = url[len('file://'):]
    if not os.path.exists(src):
        return ''
    name = os.path.basename(src)
    if name not in icons:
        picture(src, os.path.join(icon_dir, name), 128, 'png')
        icons[name] = True
    return 'file:///demo/store/icons/' + name


def row(r):
    r = dict(r)
    if 'icon' in r:
        r['icon'] = icon_of(r['icon'])
    if r.get('state') in ('installed', 'update'):
        r['state'] = 'available'
    r.pop('to', None)
    if 'desktop' in r:
        r['desktop'] = None
    return r


out = {'categories': store['store.categories'], 'lists': {}, 'apps': {}, 'shots': {}}
today = store['store.today']
for card in [today['day']] + today['week']:
    card['icon'] = icon_of(card['icon'])
    card['state'] = 'available'
    card['desktop'] = None
today['lists'] = [dict(l, rows=[row(r) for r in l['rows']]) for l in today['lists']]
today['recent'] = [row(r) for r in today.get('recent', [])]
out['today'] = today
out['recent'] = [row(r) for r in store['store.recent'][:60]]
for name, rows in store.items():
    if name.startswith('store.category/'):
        arg = name[len('store.category/'):]
        out['lists'][arg] = [row(r) for r in rows[:(30 if '/' in arg else 60)]]
for name, page in store.items():
    if not name.startswith('store.app/'):
        continue
    page = dict(page)
    page['icon'] = icon_of(page.get('icon', ''))
    page['installed'] = None
    page['removable'] = False
    page['desktop'] = None
    page['live'] = 'done'
    page['releases'] = page.get('releases', [])[:3]
    page['variants'] = [dict(v, installed=False) for v in page.get('variants', [])]
    button = page.get('button') or {}
    sub = button.get('subtitle') or ('AUR' if page.get('source') == 'aur' else 'Arch Linux')
    if button.get('label') not in ('Install',):
        sub = 'AUR' if page.get('source') == 'aur' else 'Arch Linux'
    page['button'] = {'label': 'Install', 'subtitle': sub, 'disabled': None}
    out['apps'][page['id']] = page

for url, path in shots_found.items():
    name = hashlib.sha1(url.encode()).hexdigest()[:20] + '.jpg'
    picture(path, os.path.join(shot_dir, name), 1280, 'jpg')
    out['shots'][url] = '/demo/store/shots/' + name

for page in out['apps'].values():
    page['shots'] = [shot for shot in page.get('shots') or []
                     if shot['url'] in out['shots'] or shot['url'].startswith('https://raw.githubusercontent.com/')]

thumb_dir = os.path.join(fs, 'thumbs')
fresh(thumb_dir)
catalogs = load('wall-catalogs.json')
thumbs = load('wall-thumbs.json')
walls = {'catalogs': {}, 'thumbs': {}}
for repo, cat in catalogs.items():
    pics = sorted(cat['pictures'], key=lambda p: 0 if thumbs.get(p['url']) else 1)
    keep = pics[:(96 if repo == 'dharmx/walls' else 48)]
    walls['catalogs'][repo] = {'pictures': keep}
    for p in keep:
        src = thumbs.get(p['url'])
        if src and os.path.exists(src):
            name = hashlib.sha1(p['url'].encode()).hexdigest()[:20] + '.jpg'
            shutil.copyfile(src, os.path.join(thumb_dir, name))
            walls['thumbs'][p['url']] = '/demo/thumbs/' + name

pointer_dir = os.path.join(fs, 'pointers')
fresh(pointer_dir)
pictures = load('pointer-pictures.json')
pointers = {}
for key, reply in pictures.items():
    if not reply:
        continue
    reply = json.loads(reply)
    for part in ('arrow', 'hand', 'text'):
        src = reply[part]
        name = os.path.basename(src)
        shutil.copyfile(src, os.path.join(pointer_dir, name))
        reply[part] = '/demo/pointers/' + name
    pointers[key] = reply
walls['pointers'] = pointers

for name, data in (('demo-store.json', out), ('demo-walls.json', walls)):
    text = json.dumps(data, ensure_ascii=False, separators=(',', ':'))
    leaks = re.findall(r'/tmp/claude|/home/marsian|/scratchpad/|sandbox/home|marsian(?!83)', text)
    if leaks:
        print([m for m in re.findall(r".{60}scratchpad.{40}", text)][:3])
        sys.exit(f'{name} leaks: {sorted(set(leaks))}')
    open(os.path.join(page_dir, name), 'w').write(text)
    print(name, len(text))
print('icons', len(icons), 'shots', len(out['shots']), 'thumbs', len(walls['thumbs']), 'pointers', len(pointers))
