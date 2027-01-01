(() => {
  const CORE_SOCKET = '/run/mars/mars-dev/core.sock';
  const CORE_WAIT_STEP_MS = 50;
  const CORE_WAIT_STEPS = 400;
  const POWER_SUPPLY = '/run/mars-sys/sys/class/power_supply';
  const DEFAULT_CPUS = 2;
  const DEFAULT_MEMORY_MIB = 512;

  async function controlledByWorker() {
    if (!navigator.serviceWorker) throw new Error('this browser has no service workers');
    await navigator.serviceWorker.register('fs-sw.js');
    const { active } = await navigator.serviceWorker.ready;
    if (navigator.serviceWorker.controller) return;
    await new Promise((resolve) => {
      navigator.serviceWorker.addEventListener('controllerchange', resolve, { once: true });
      active.postMessage({ t: 'claim' });
    });
  }

  async function imageVersion() {
    const response = await fetch('img/current.json', { cache: 'no-cache' });
    if (!response.ok) throw new Error(`img/current.json: ${response.status}`);
    return (await response.json()).version;
  }

  async function savedMachines(name) {
    const storage = await navigator.storage?.getDirectory?.().catch(() => null);
    if (!storage) return null;
    for await (const other of storage.keys()) {
      if (other.endsWith('.snap') && other !== name) storage.removeEntry(other).catch(() => {});
    }
    return {
      async read() {
        try {
          return new Uint8Array(await (await (await storage.getFileHandle(name)).getFile()).arrayBuffer());
        } catch (e) {
          if (e?.name !== 'NotFoundError') throw e;
          return null;
        }
      },
      async write(bytes) {
        const writable = await (await storage.getFileHandle(name, { create: true })).createWritable();
        await writable.write(bytes);
        await writable.close();
      },
      forget() {
        storage.removeEntry(name).catch(() => {});
      },
    };
  }

  async function restored(sdk, options, saved) {
    try {
      const bytes = await saved.read();
      return bytes && await sdk.createKernel({ ...options, restore: sdk.decodeSnapshot(bytes) });
    } catch (e) {
      console.warn('[linux] the saved machine could not be resumed', e);
      saved.forget();
      return null;
    }
  }

  async function save(sdk, vm, saved) {
    try {
      await saved.write(sdk.encodeSnapshot(await vm.snapshot({ dropCaches: true })));
    } catch (e) {
      console.warn('[linux] saving the machine', e);
      saved.forget();
    }
  }

  async function coreStarted(vm) {
    for (let step = 0; step < CORE_WAIT_STEPS; step++) {
      if ((await vm.exec('test', ['-S', CORE_SOCKET], { user: 'user' })).exitCode === 0) return;
      await new Promise((resolve) => setTimeout(resolve, CORE_WAIT_STEP_MS));
    }
    throw new Error('mars-core did not start');
  }

  function followBattery(vm) {
    navigator.getBattery?.().then((battery) => {
      const write = () => {
        const status = battery.charging ? (battery.level >= 1 ? 'Full' : 'Charging') : 'Discharging';
        const capacity = Math.round(battery.level * 100);
        const script = `mkdir -p ${POWER_SUPPLY}/BAT0 ${POWER_SUPPLY}/AC && cd ${POWER_SUPPLY}`
          + ` && echo Battery > BAT0/type && echo 1 > BAT0/present && echo ${capacity} > BAT0/capacity`
          + ` && echo ${status} > BAT0/status`
          + ` && printf 'POWER_SUPPLY_NAME=BAT0\\nPOWER_SUPPLY_TYPE=Battery\\nPOWER_SUPPLY_PRESENT=1\\nPOWER_SUPPLY_STATUS=${status}\\nPOWER_SUPPLY_CAPACITY=${capacity}\\n' > BAT0/uevent`
          + ` && echo Mains > AC/type && echo ${battery.charging ? 1 : 0} > AC/online`;
        vm.exec('sh', ['-c', script], { user: 'root' }).catch(() => {});
      };
      write();
      for (const type of ['levelchange', 'chargingchange']) battery.addEventListener(type, write);
    });
  }

  async function attachBluetooth(sdk, vm) {
    try {
      const central = new sdk.WebBluetoothCentral();
      await vm.bluetooth.attach(new sdk.VirtualLeController({ central }));
      globalThis.marsBluetooth = central;
    } catch (e) {
      console.warn('[linux] bluetooth', e);
    }
  }

  async function boot(params, desk) {
    navigator.storage?.persist?.().catch(() => {});
    const [version] = await Promise.all([imageVersion(), controlledByWorker()]);
    const sdk = await import('./unkernel/web.mjs');
    const audio = sdk.createAudioOut();
    for (const type of ['pointerdown', 'keydown']) addEventListener(type, () => audio.resume(), { capture: true });
    const options = {
      distro: new URL(`img/${version}/marsweb.erofs`, location).href,
      kernel: new URL(`img/${version}/unkernel.wasm`, location).href,
      worker: true, sound: audio, bluetooth: true,
      cpus: Number(params.get('cpus') ?? DEFAULT_CPUS),
      memoryMiB: Number(params.get('mem') ?? DEFAULT_MEMORY_MIB),
      log: (message) => console.log('[linux]', message),
    };
    const saved = await savedMachines(`vm-${version}-${options.cpus}-${options.memoryMiB}.snap`);
    const resumed = saved && !params.has('fresh') ? await restored(sdk, options, saved) : null;
    const vm = resumed ?? await sdk.createKernel(options);
    globalThis.marsHypr = marsHyprWeb.start(vm, desk);
    await coreStarted(vm);
    if (saved && !resumed) await save(sdk, vm, saved);
    await attachBluetooth(sdk, vm);
    followBattery(vm);
    globalThis.marsVm = vm;
    return vm;
  }

  async function connectCore(vm, link) {
    const socat = await vm.spawn('socat', ['-', `UNIX-CONNECT:${CORE_SOCKET}`], { pty: false, user: 'user' });
    socat.stderr.cancel();
    const writer = socat.stdin.getWriter();
    link.opened({ send: (text) => writer.write(text), close: () => socat.close() });
    const reader = socat.stdout.pipeThrough(new TextDecoderStream()).getReader();
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      link.data(value);
    }
    link.closed();
  }

  async function readFile(vm, path) {
    const out = await vm.exec('cat', [path], { encoding: 'buffer', user: 'user' });
    return out.exitCode === 0 ? out.stdout : null;
  }

  globalThis.marsLinux = { boot, connectCore, readFile };
})();
