import json
import re
import sys

recorded_path, schemes_path, out_path, settings_index_path = sys.argv[1:5]
rec = json.load(open(recorded_path))
schemes = json.load(open(schemes_path))
T = {k: v for k, v in rec['topics'].items() if not k.startswith(('hypr.bar/', 'calendar.events/'))}
R = rec['replies']


def put(name, data, ready=True):
    T[name] = {'data': data, 'ready': ready}


def patch(name, **values):
    T[name]['data'].update(values)


put('region', {'time_zone': 'UTC', 'time_zone_city': '', 'time_zone_offset': 'UTC', 'ntp': True,
               'ntp_available': True, 'hours24': True, 'language': 'en_US.UTF-8',
               'language_name': 'English (United States)', 'formats': 'en_US.UTF-8',
               'formats_name': 'English (United States)'})
R['region.read'] = {'t': 'ok', 'data': {}}
R['about.read'] = {'t': 'ok', 'data': {
    'os': {'name': 'Mars', 'version': 'rolling'}, 'mars': None, 'device': 'A browser tab',
    'processor': 'WebAssembly', 'cores': 1, 'graphics': ['WebGL 2'], 'memory_bytes': 268435456,
    'disk': {'total': 0, 'free': 0}, 'kernel': None, 'hyprland': None}}
put('users/all', {'me': {'uid': 1000, 'name': 'visitor', 'full_name': 'Visitor', 'picture': '', 'admin': True},
                  'others': []})

vpn = json.dumps(T['vpn']['data'], ensure_ascii=False)
vpn = vpn.replace('Albania', 'Netherlands').replace('al-tia-wg-001', 'nl-ams-wg-001')
T['vpn']['data'] = json.loads(vpn)

put('wallpaper', {'busy': False, 'bytes': 0, 'default_strength': 0.85, 'favourites': {},
                  'file': '/demo/olympus-mons.jpg', 'follow': True, 'name': 'olympus mons',
                  'origin': '', 'recolour': True, 'recolours': {'made_for_scheme': False, 'other': True},
                  'strength': 0.85})
R['wallpaper.catalog'] = {'t': 'err', 'code': 'unavailable', 'msg': 'Wallpapers download in the real Mars'}

patch('display', backlight={'device': 'backlight', 'level': 0.6, 'max': 100, 'percent': 60, 'value': 60})
patch('power.battery', battery=86, footer='Health 100% · 12 cycles', watts=6.4, seconds=None,
      glyph='󰂉', panel_glyph='󰂉')
put('power.cpu', {'text': 'CPU  6.2 W · 52 °C'})
put('session', {'compositor': 'hyprland', 'compositor_locked': False, 'locked': False, 'ready': True, 'sleeping': False})

act = T['activity']['data']
act['groups'] = [g for g in act['groups'] if g['id'] == 'mars']
act['summary'] = {
    'battery': {'charging': True, 'cycles': 12, 'health_percent': 100, 'percent': 86},
    'cpu': {'celsius': 52.0, 'cores': 8, 'ghz': 2.4, 'model': 'Your computer', 'percent': 9.0, 'threads': 8,
            'last_minute': {'levels': [0.08, 0.12, 0.07, 0.09], 'tops': []}},
    'disk': {'model': 'Browser storage', 'total_bytes': 512000000000, 'used_bytes': 128000000000, 'bytes_per_second': 0},
    'gpu': {'busy_percent': 3.0, 'memory_bytes': 268435456, 'name': 'WebGL 2',
            'last_minute': {'levels': [0.02, 0.03, 0.02, 0.03], 'tops': [None, None, None, None]}},
    'memory': {'total_bytes': 16000000000, 'used_bytes': 4200000000, 'swap_total_bytes': 0, 'swap_used_bytes': 0,
               'last_minute': {'levels': [0.26, 0.26, 0.27, 0.26], 'tops': []}},
    'npu': {'name': ''},
    'network': {'down_bytes_per_second': 1200, 'up_bytes_per_second': 300},
}
act['energy'] = {'measured': False, 'meters': [], 'idle_w': 0.0, 'package_w': 0.0, 'total_w': 0.0}

put('audio', {'ready': True, 'connecting': False,
              'sink': {'node': 41, 'name': 'Speakers', 'volume': 0.62, 'muted': False},
              'source': {'node': 42, 'name': 'Microphone', 'volume': 0.8, 'muted': True},
              'bar': {'glyph': '󰕾', 'tooltip': 'Speakers · 62%'}})
put('audio.sinks', [{'id': 'speakers', 'node': 41, 'label': 'Speakers', 'icon': 'audio-speakers', 'default': True},
                    {'id': 'headphones', 'node': 43, 'label': 'Headphones', 'icon': 'audio-headphones', 'default': False}])
put('audio.sources', [{'id': 'mic', 'node': 42, 'label': 'Microphone', 'icon': 'audio-input-microphone', 'default': True}])

nets = [('Mars Base', 4, True), ('Olympus Mons', 3, False), ('Valles Marineris', 2, False), ('Gale Crater', 1, False)]
put('wifi', {'state': 'connected', 'powered': True, 'scanning': False,
             'network': {'id': 'net0', 'name': 'Mars Base', 'bars': 4, 'dbm': -48}, 'subtitle': 'Mars Base',
             'bar': {'glyph': '󰤨', 'tooltip': 'Mars Base'}})
put('wifi.bar', {'kind': 'connected', 'name': 'Mars Base', 'bars': 4, 'hotspot': False, 'glyph': '󰤨', 'tooltip': 'Mars Base'})
put('wifi.networks', [{'id': f'net{i}', 'name': n, 'security': 'psk', 'known': k, 'open': False, 'enterprise': False,
                       'bars': b, 'dbm': -40 - 10 * i, 'joining': False, 'asking': False, 'tooltip': n}
                      for i, (n, b, k) in enumerate(nets) if i])
put('wifi.saved', [{'id': 'net0', 'name': 'Mars Base', 'hidden': False, 'auto': True, 'sub': 'Joins automatically', 'kind': 'psk'}])

put('bluetooth', {'state': 'on', 'discovering': False, 'subtitle': '1 connected', 'bar': {'glyph': '󰂱', 'tooltip': 'Headphones'}})
put('bluetooth.bar', {'kind': 'connected', 'devices': ['Headphones'], 'glyph': '󰂱', 'tooltip': 'Headphones · 70%'})
put('bluetooth.devices', [
    {'id': 'bt0', 'group': 'mine', 'name': 'Headphones', 'address': '00:00:00:00:00:01', 'icon': 'audio-headphones',
     'glyph': '󰋋', 'kind': 'headphones', 'connected': True, 'battery': 70, 'charging': False, 'low': False, 'critical': False},
    {'id': 'bt1', 'group': 'mine', 'name': 'Keyboard', 'address': '00:00:00:00:00:02', 'icon': 'input-keyboard',
     'glyph': '󰌌', 'kind': 'keyboard', 'connected': False, 'charging': False, 'low': False, 'critical': False}])

put('notify', {'dnd': False, 'server': 'owned', 'dnd_from': 'saved'})
put('notify.list', [])
put('notify.toasts', [])
put('clipboard', {'state': 'ready', 'error': None, 'total': 4})
TEXT = '\U000F014D'
put('clipboard.items', [
    {'id': '4', 'kind': 'text', 'preview': 'Welcome to Mars, running in your browser', 'haystack': 'welcome mars browser',
     'glyph': TEXT, 'title': 'Welcome to Mars, running in your browser', 'meta': None},
    {'id': '3', 'kind': 'color', 'preview': '#FF8A4C', 'haystack': '#ff8a4c orange', 'color': '#FF8A4C', 'swatch': '#FF8A4C',
     'glyph': None, 'title': '#FF8A4C', 'meta': None},
    {'id': '2', 'kind': 'text', 'preview': 'sudo pacman -Syu', 'haystack': 'sudo pacman syu',
     'glyph': TEXT, 'title': 'sudo pacman -Syu', 'meta': None},
    {'id': '1', 'kind': 'text', 'preview': 'https://github.com/marsian83/mars-wallpapers', 'haystack': 'github wallpapers',
     'glyph': TEXT, 'title': 'https://github.com/marsian83/mars-wallpapers', 'meta': None},
])
put('hypr.monitors', [])
put('hypr.workspaces', [])
put('hypr.active', {'window': None, 'class': '', 'title': '', 'fullscreen': 0, 'pid': None, 'opaque': False})
put('media.now', {}, ready=False)
put('emoji.table', [])

for kind in ('code', 'text'):
    first = T['fonts.catalog']['data'][kind][0]
    if first['family'] == 'GeistMono Nerd Font':
        first['family'] = 'GeistMono Nerd Font Propo'
T['vpn']['data']['location'] = 'Not protected'
W = T['windows']['data']
for key in ('press', 'shake', 'throw'):
    W.setdefault(key, {})['installed'] = True
W['glass']['bend_installed'] = True
W['solid_apps'] = [{'class': 'mpv', 'icon': '/demo/store/icons/72a6e6bbe1dd9e4fe9d9baf4a42a8250.png', 'name': 'mpv'},
                   {'class': 'org.videolan.VLC', 'icon': '/demo/store/icons/4302661e2c753d6be5a1c6931b985669.png', 'name': 'VLC'},
                   {'class': 'steam', 'icon': '/demo/store/icons/5ed21841b8d2eef668f1396667fcaf1f.png', 'name': 'Steam'}]
T['fonts']['data'] = {'code': {'id': 'geist-mono', 'family': 'GeistMono Nerd Font Propo'}, 'text': {'id': 'geist', 'family': 'Geist'}}
T['vpn']['data']['server']['glyph'] = '\U000F01E7'
index = json.load(open(settings_index_path))

text = json.dumps({'welcome': rec['welcome'], 'topics': T, 'replies': R, 'schemes': schemes, 'settingsIndex': index}, ensure_ascii=False,
                  separators=(',', ':'))
text = text.replace('"profile":"dev"', '"profile":"live"')
host = open('/etc/hostname').read().strip()
if host:
    text = text.replace(host, 'mars')
leaks = re.findall(r'marsian(?!83/mars-wallpapers)|/tmp/claude|/home/|Kolkata|Galaxy|SAMSUNG|Albania|258V|VSCode' + (f'|{host}' if host else ''), text)
if leaks:
    sys.exit(f'leaks: {sorted(set(leaks))}')
open(out_path, 'w').write(text)
print(len(text), 'bytes')
