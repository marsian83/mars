(() => {
  const SIGNAL = ['\u{F092F}', '\u{F091F}', '\u{F0922}', '\u{F0925}', '\u{F0928}'];
  const WIFI_OFF = '\u{F092E}';
  const WIFI_WAIT = '\u{F092B}';
  const BT_ON = '\u{F00AF}';
  const BT_CONNECTED = '\u{F00B1}';
  const BT_OFF = '\u{F00B2}';
  const JOIN_MS = 1200;
  const SCAN_MS = 1400;
  const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
  const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];

  const EVENTS = [
    { days: 0, from: '23:00', to: '23:30', title: 'Call with Alice', color: 'accent', link: true },
    { days: 0, from: '09:30', to: '09:45', title: 'Stand-up', color: 'accent_alt' },
    { days: 1, from: '13:00', to: '14:00', title: 'Lunch with Bob', color: 'accent' },
    { days: 3, from: '10:00', to: '11:00', title: 'Design review', color: 'accent_alt', link: true },
    { days: 6, from: '18:00', to: '20:00', title: 'Charlie’s birthday', color: 'accent' },
    { days: -2, from: '16:00', to: '17:00', title: 'Release notes', color: 'accent_alt' },
    { days: 12, from: '11:00', to: '12:00', title: 'Dentist', color: 'accent' },
  ];

  const pad = (n) => String(n).padStart(2, '0');
  const isoDay = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

  function isoWeek(date) {
    const d = new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()));
    d.setUTCDate(d.getUTCDate() + 4 - (d.getUTCDay() || 7));
    return Math.ceil(((d - Date.UTC(d.getUTCFullYear(), 0, 1)) / 86400000 + 1) / 7);
  }

  function eventRows() {
    const now = new Date();
    return EVENTS.map((event) => {
      const at = (time) => {
        const [hours, minutes] = time.split(':').map(Number);
        return new Date(now.getFullYear(), now.getMonth(), now.getDate() + event.days, hours, minutes);
      };
      const start = at(event.from);
      const end = at(event.to);
      return {
        kind: 'event', key: `${isoDay(start)}|${event.title}`, id: `${isoDay(start)}|${event.title}`,
        day: isoDay(start), title: event.title, sub: `${event.from} – ${event.to}`, color: event.color,
        start: start.getTime() / 1000, past: end < now, link: event.link ? 'https://example.com/call' : undefined,
        join: event.link && end >= now ? 'pill' : 'hidden',
      };
    }).sort((a, b) => a.start - b.start);
  }

  function calendarState() {
    const now = new Date();
    const next = eventRows().find((row) => !row.past && row.day === isoDay(now));
    return {
      calendars: 1, loading: false, title: 'Today', today: isoDay(now), next,
      hero: { day: String(now.getDate()), weekday: WEEKDAYS[now.getDay()], week: `${MONTHS[now.getMonth()]} · Week ${isoWeek(now)}` },
    };
  }

  const networks = [
    { id: 'net0', name: 'Mars Base', bars: 4, known: true, lock: true },
    { id: 'net1', name: 'Olympus Mons', bars: 3, known: false, lock: true },
    { id: 'net2', name: 'Valles Marineris', bars: 2, known: false, lock: true },
    { id: 'net3', name: 'Gale Crater', bars: 1, known: false, lock: false },
  ];

  const devices = [
    { id: 'bt0', name: 'Headphones', address: '00:00:00:00:00:01', glyph: '\u{F02CB}', icon: 'audio-headphones', kind: 'headphones', connected: true, battery: 70 },
    { id: 'bt1', name: 'Keyboard', address: '00:00:00:00:00:02', glyph: '\u{F030C}', icon: 'input-keyboard', kind: 'keyboard', connected: false },
  ];

  globalThis.createDemoLive = ({ publish }) => {
    let wifiOn = true;
    let joined = 'net0';
    let joining = '';
    let scanning = false;
    let bluetoothOn = true;

    function publishWifi() {
      const current = wifiOn ? networks.find((n) => n.id === joined) : null;
      const state = !wifiOn ? 'off' : current ? 'connected' : joining ? 'connecting' : 'disconnected';
      const rows = wifiOn ? networks.filter((n) => n !== current).map((n) => ({
        id: n.id, name: n.name, group: n.known ? 'known' : 'other', glyph: SIGNAL[n.bars], lock: n.lock,
        known: n.known ? n.id : null, connected: false, joining: joining === n.id,
        sub: joining === n.id ? 'Joining…' : null, tooltip: n.lock ? 'WPA Personal' : 'No password',
      })) : [];
      const grouped = rows.some((r) => r.group === 'known') && rows.some((r) => r.group === 'other');
      rows.sort((a, b) => (a.group === b.group ? 0 : a.group === 'known' ? -1 : 1));
      const known = networks.filter((n) => n.known);
      publish('wifi', {
        state, on: wifiOn,
        glyph: !wifiOn ? WIFI_OFF : current ? SIGNAL[current.bars] : SIGNAL[4],
        sub: { off: 'Off', connected: 'Connected', connecting: 'Joining…', disconnected: 'Not connected' }[state], switch: wifiOn, switchable: true,
        current: current ? { id: current.id, name: current.name, glyph: SIGNAL[current.bars], known: current.id, sub: '5 GHz · 866 Mb/s' } : null,
        lists: wifiOn, more: true, scanning, list_title: grouped ? 'Known Networks' : 'Networks',
        list_empty: null, saved: String(known.length), hotspot: 'Off', can_host: true,
      });
      publish('wifi.networks', rows);
      publish('wifi.saved', known.map((n) => ({ id: n.id, name: n.name, sub: '', auto: true, hidden: false, kind: 'WPA Personal' })));
      publish('wifi.link', current ? {
        joined: true, id: current.id, name: current.name, signal: 'Excellent · -48 dBm', band: '5 GHz · Channel 44',
        speed: '↓ 866 Mb/s   ↑ 780 Mb/s', security: 'WPA3 Personal', time: '2 h 14 min', bssid: '02:00:00:00:00:00',
        ip4: '192.168.1.24', ip6: '', router: '192.168.1.1', dns: '192.168.1.1', ip6_shown: false,
        live: { address: '192.168.1.24', mask: '255.255.255.0', router: '192.168.1.1', servers: ['192.168.1.1'] },
      } : { joined: false });
      publish('wifi.bar', {
        kind: state, name: current?.name ?? '', bars: current?.bars ?? 0, hotspot: false,
        glyph: { off: WIFI_OFF, connected: SIGNAL[current?.bars], connecting: WIFI_WAIT, disconnected: SIGNAL[0] }[state],
        tooltip: { off: 'Wi-Fi is off', connected: current?.name, connecting: 'Joining…', disconnected: 'Not connected' }[state],
      });
    }

    function publishBluetooth() {
      const connected = bluetoothOn ? devices.filter((d) => d.connected) : [];
      const subtitle = !bluetoothOn ? 'Off' : connected.length ? `${connected.length} connected` : 'On';
      const bar = {
        glyph: !bluetoothOn ? BT_OFF : connected.length ? BT_CONNECTED : BT_ON,
        tooltip: !bluetoothOn ? 'Bluetooth off' : connected.map((d) => d.name).join(', ') || 'Bluetooth',
      };
      publish('bluetooth', {
        state: bluetoothOn ? 'on' : 'off', on: bluetoothOn, glyph: bar.glyph, sub: subtitle, subtitle, switch: bluetoothOn,
        switchable: true, discovering: false, others_empty: 'No other devices nearby', bar,
      });
      publish('bluetooth.devices', bluetoothOn ? devices.map((d) => ({
        ...d, group: 'mine', paired: true, info: true, charging: false, low: false, critical: false,
        sub: d.connected ? 'Connected' : 'Not connected',
      })) : []);
      publish('bluetooth.bar', {
        kind: !bluetoothOn ? 'off' : connected.length ? 'connected' : 'on', devices: connected.map((d) => d.name), ...bar,
      });
    }

    function publishCalendar() {
      publish('calendar', calendarState());
      publish('calendar.list', [{ id: 'demo', name: 'Demo', color: 'accent' }]);
    }

    function everyMidnight() {
      const now = new Date();
      const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
      setTimeout(() => { publishCalendar(); everyMidnight(); }, midnight - now + 1000);
    }

    const connect = (id, connected) => {
      const device = devices.find((d) => d.id === id);
      if (device) device.connected = connected;
      publishBluetooth();
      return {};
    };

    return {
      start() {
        publishWifi();
        publishBluetooth();
        publishCalendar();
        everyMidnight();
      },
      events(range) {
        const [from, to] = range.split('/');
        return eventRows().filter((row) => row.day >= from && row.day <= to);
      },
      handlers: {
        'wifi.power': ({ on }) => { wifiOn = on === 'toggle' || on === undefined ? !wifiOn : !!on; publishWifi(); return {}; },
        'wifi.scan': () => {
          scanning = true;
          publishWifi();
          setTimeout(() => { scanning = false; publishWifi(); }, SCAN_MS);
          return {};
        },
        'wifi.join': ({ network }) => {
          const net = networks.find((n) => n.id === network);
          if (!net) return {};
          joining = net.id;
          publishWifi();
          setTimeout(() => { joining = ''; joined = net.id; net.known = true; publishWifi(); }, JOIN_MS);
          return { joined: true };
        },
        'wifi.disconnect': () => { joined = ''; publishWifi(); return {}; },
        'wifi.forget': ({ known }) => {
          const net = networks.find((n) => n.id === known);
          if (net) net.known = false;
          if (joined === known) joined = '';
          publishWifi();
          return {};
        },
        'bluetooth.power': ({ on }) => { bluetoothOn = on === 'toggle' || on === undefined ? !bluetoothOn : !!on; publishBluetooth(); return {}; },
        'bluetooth.connect': ({ device }) => connect(device, true),
        'bluetooth.disconnect': ({ device }) => connect(device, false),
      },
    };
  };
})();
