// Drives the real app with a virtual mouse and keyboard inside a private
// headless GNOME Shell. See ../run.sh.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const env = k => GLib.getenv(k);
const SCALE = +(env('GT_SCALE') ?? 1); // the desktop's text scale
const OUT = env('GT_OUT'), APP = env('GT_APP'), DATA = `${OUT}/data`, TRACE = `${OUT}/trace`;
const sleep = ms => new Promise(r => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => (r(), GLib.SOURCE_REMOVE)));
const report = [];
let failures = 0;

function check(ok, name, detail = '') {
    if (!ok) failures++;
    report.push(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : ` -> ${detail}`}`);
    GLib.file_set_contents(`${OUT}/report.txt`, report.join('\n') + '\n');
}

function read(path) {
    try {
        return new TextDecoder().decode(GLib.file_get_contents(path)[1]);
    } catch {
        return '';
    }
}

export default class Driver extends Extension {
    enable() {
        if (this.started) return;
        this.started = true;
        this[env('GT_MODE') || 'run']().catch(e => check(false, 'driver crashed', `${e}\n${e.stack}`))
            .finally(() => {
                this.proc?.force_exit();
                this.other?.force_exit();
                GLib.file_set_contents(`${OUT}/done`, `${failures}`);
            });
    }

    disable() {}

    launch(args = []) {
        const l = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_MERGE});
        l.setenv('SUMTIMER_DIR', DATA, true);
        l.setenv('SUMTIMER_TRACE', TRACE, true);
        l.setenv('DISPLAY', env('DISPLAY'), true);
        if (env('XAUTHORITY')) l.setenv('XAUTHORITY', env('XAUTHORITY'), true);
        l.unsetenv('WAYLAND_DISPLAY');
        l.setenv('WINIT_X11_SCALE_FACTOR', String(SCALE), true);
        return l.spawnv([APP, ...args]);
    }

    output(proc) {
        return new Promise(resolve => proc.communicate_utf8_async(null, null,
            (p, res) => resolve(p.communicate_utf8_finish(res)[1])));
    }

    get state() {
        try { return JSON.parse(read(`${DATA}/state.json`)); } catch { return {timers: [], stopwatch: {laps: []}}; }
    }

    timer(name) { return this.state.timers.find(t => t.name === name); }
    phase(t) { return t && (typeof t.phase === 'string' ? t.phase : Object.keys(t.phase)[0]); }
    remaining(t) {
        const p = this.phase(t);
        if (p === 'Paused') return t.phase.Paused.remaining;
        if (p === 'Running') return t.phase.Running.deadline - Date.now();
        return p === 'Ready' ? t.duration : 0;
    }

    windows() {
        return global.get_window_actors().map(a => a.meta_window);
    }
    win(title) { return this.windows().find(w => w.title === title); }

    trace(which) {
        return read(`${TRACE}.${which}`).split('\n').filter(Boolean).map(l => {
            const [label, x, y] = l.split('\t');
            return {label, x: +x, y: +y};
        });
    }
    has(label, which = 'main') { return this.trace(which).some(c => c.label === label); }
    shownTimes() { return this.trace('main').filter(c => c.label.startsWith('digits:')).map(c => c.label.slice(7)); }

    async move(x, y) {
        this.pointer.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
        await sleep(90);
    }
    async press(state) {
        this.pointer.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, state);
        await sleep(90);
    }
    get window() { return this.win('SumTimer'); }
    get frame() { return this.window.get_frame_rect(); }
    // The app's own points to screen pixels: text scale times the size setting.
    get zoom() { return SCALE * (this.state.settings?.scale ?? 100) / 100; }
    size() {
        const r = this.frame;
        return [Math.round(r.width / this.zoom), Math.round(r.height / this.zoom)].join('x');
    }
    async tap(x, y) {
        // Glide on, as a real mouse does, instead of jumping.
        await this.move(x - 3, y - 2);
        await this.move(x, y);
        await this.press(Clutter.ButtonState.PRESSED);
        await this.press(Clutter.ButtonState.RELEASED);
        await sleep(350);
    }
    // A spot on the card with no control on it: top centre.
    blank() {
        const r = this.frame;
        return [r.x + r.width / 2, r.y + 23 * this.zoom];
    }
    async panel() {
        if (this.has('panel')) return;
        await this.tap(...this.blank());
        await this.waitFor(() => this.has('panel'), 3000);
        await sleep(700);
    }
    async page(name) {
        await this.panel();
        await this.click(name);
    }
    async fold() {
        if (!this.has('panel')) return;
        await this.key(Clutter.KEY_Escape);
        // A focused text field takes the first Esc.
        if (this.has('panel')) await this.key(Clutter.KEY_Escape);
        await sleep(900);
    }
    at(label, nth = 0, which = 'main') {
        const c = this.trace(which).filter(x => x.label === label)[nth];
        const w = which === 'main' ? this.window : this.win("Time's up");
        if (!c || !w) return null;
        const r = w.get_frame_rect();
        return [r.x + c.x, r.y + c.y];
    }
    async click(label, nth = 0, which = 'main') {
        // The alarm holds its buttons for a moment after it appears.
        if (which === 'alarm') await sleep(700);
        const p = this.at(label, nth, which);
        if (!p) {
            check(false, `control "${label}" #${nth} on screen`, `${this.trace(which).map(x => x.label)}`);
            return;
        }
        await this.tap(...p);
    }
    async hover(label, nth = 0) {
        const p = this.at(label, nth);
        if (p) await this.move(...p);
        await sleep(500);
    }
    async away() {
        await this.move(700, 700);
        await sleep(300);
    }
    seed(book) {
        GLib.mkdir_with_parents(DATA, 0o755);
        GLib.file_set_contents(`${DATA}/state.json`, JSON.stringify(
            {timers: [], stopwatch: {acc: 0, started: null, laps: []}, next_id: 900, ...book}));
    }
    many(n, ms = 3600000) {
        const at = Date.now();
        const names = ['Tea', 'Reading', 'Laundry', 'Pasta', 'Focus', 'Call mum', 'Bread', 'Break'];
        return Array.from({length: n}, (_, i) => ({
            id: i + 1, name: n > 8 ? `${names[i % 8]} ${i + 1}` : names[i], duration: ms, span: ms,
            phase: {Running: {deadline: at + ms - (i * 37 % 50 + 3) * ms / 60}},
        }));
    }
    async quit() {
        this.proc?.force_exit();
        await this.waitFor(() => !this.window, 4000);
        await sleep(500);
    }
    async clearTimers() {
        await this.page('Timers');
        for (let i = this.state.timers.length; i > 0; i--) await this.click('✖', 0);
    }
    onScreen(r = this.frame) {
        const area = global.workspace_manager.get_active_workspace().get_work_area_for_monitor(this.window.get_monitor());
        return r.x >= area.x - 1 && r.y >= area.y - 1 && r.x + r.width <= area.x + area.width + 1 &&
            r.y + r.height <= area.y + area.height + 1;
    }
    // Calls the taskbar icon the way a desktop does on a click.
    trayItem() {
        const names = Gio.DBus.session.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
            'ListNames', null, null, Gio.DBusCallFlags.NONE, -1, null).deepUnpack()[0];
        return names.find(n => n.startsWith('org.kde.StatusNotifierItem-'));
    }
    trayClick() {
        Gio.DBus.session.call(this.trayItem(), '/StatusNotifierItem', 'org.kde.StatusNotifierItem', 'Activate',
            new GLib.Variant('(ii)', [0, 0]), null, Gio.DBusCallFlags.NONE, -1, null, null);
    }
    // Clicks the icon in the top bar, then an entry of its menu, by mouse.
    async trayMenu(label) {
        const key = Object.keys(Main.panel.statusArea).find(k => k.startsWith('appindicator'));
        const button = Main.panel.statusArea[key];
        const middle = actor => {
            const [x, y] = actor.get_transformed_position(), [w, h] = actor.get_transformed_size();
            return [x + w / 2, y + h / 2];
        };
        if (!button) return check(false, 'taskbar icon is in the top bar', Object.keys(Main.panel.statusArea));
        await this.tap(...middle(button));
        const entry = () => button.menu.isOpen && button.menu._getMenuItems().find(i => i.label?.text === label);
        const item = await this.waitFor(entry, 3000) && entry();
        check(!!item, 'clicking the taskbar icon shows its menu', button.menu._getMenuItems().map(i => i.label?.text));
        if (item) {
            await sleep(400);
            await this.tap(...middle(item.actor ?? item));
        }
    }
    async key(sym) {
        this.keyboard.notify_keyval(GLib.get_monotonic_time(), sym, Clutter.KeyState.PRESSED);
        await sleep(40);
        this.keyboard.notify_keyval(GLib.get_monotonic_time(), sym, Clutter.KeyState.RELEASED);
        await sleep(120);
    }
    // Press, then send repeats the way a held key does, then release.
    async hold(sym, ms) {
        this.keyboard.notify_keyval(GLib.get_monotonic_time(), sym, Clutter.KeyState.PRESSED);
        await sleep(ms);
        this.keyboard.notify_keyval(GLib.get_monotonic_time(), sym, Clutter.KeyState.RELEASED);
        await sleep(250);
    }
    async type(text) {
        for (const ch of text) await this.key(Clutter.unicode_to_keysym(ch.codePointAt(0)));
        await sleep(200);
    }
    async custom(name, time) {
        await this.panel();
        await this.click('field:name');
        await this.type(name);
        await this.click('field:time');
        await this.type(time);
        await this.key(Clutter.KEY_Return);
        await sleep(300);
    }

    async shot(name) {
        const stream = Gio.File.new_for_path(`${OUT}/${name}.png`).replace(null, false, Gio.FileCreateFlags.NONE, null);
        const s = new Shell.Screenshot();
        await new Promise(resolve => s.screenshot(false, stream, (o, res) => { o.screenshot_finish(res); resolve(); }));
        stream.close(null);
    }

    async waitFor(what, ms = 8000) {
        for (let t = 0; t < ms; t += 100) {
            if (what()) return true;
            await sleep(100);
        }
        return false;
    }

    chimes() { return read(`${OUT}/chimes`).split('\n').filter(Boolean).length; }

    alarmChecks(tag) {
        const a = this.win("Time's up");
        check(!!a, `${tag}: alarm window appears`, this.windows().map(w => w.title));
        if (!a) return;
        const r = a.get_frame_rect(), m = global.display.get_monitor_geometry(a.get_monitor());
        check(r.width === m.width && r.height === m.height, `${tag}: alarm covers the screen`, `${r.width}x${r.height}`);
        const stack = global.display.sort_windows_by_stacking(this.windows());
        check(stack.at(-1) === a || stack.at(-1)?.title.startsWith("Time's up"), `${tag}: alarm is on top of everything`,
            stack.map(w => w.title));
        // Every button lies well inside the card.
        const [x0, y0] = this.at('card:min', 0, 'alarm'), [x1, y1] = this.at('card:max', 0, 'alarm');
        const out = this.trace('alarm').filter(c => !c.label.startsWith('card:')).filter(c =>
            r.x + c.x < x0 + 30 || r.x + c.x > x1 - 30 || r.y + c.y < y0 + 30 || r.y + c.y > y1 - 30);
        check(out.length === 0 && x0 >= r.x && y1 <= r.y + r.height, `${tag}: buttons inside the card`,
            `${out.map(c => c.label)} card ${x0},${y0} ${x1},${y1}`);
    }

    async setup() {
        await sleep(2500);
        Main.overview.hide();
        const seat = global.stage.context.get_backend().get_default_seat();
        this.pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this.keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        await sleep(1000);
        // A headless seat has no mouse until it is first used, and Xwayland drops
        // the first button press it ever sees. Use it once on the empty desktop.
        for (let i = 0; i < 6; i++) await this.move(1500 + i * 20, 900);
        await this.press(Clutter.ButtonState.PRESSED);
        await this.press(Clutter.ButtonState.RELEASED);
        await sleep(500);
        Main.panel.statusArea.dateMenu.menu.close();
        Main.overview.hide();
        await sleep(800);
    }

    async start() {
        this.proc = this.launch();
        check(await this.waitFor(() => this.window && (this.has('add') || this.has('mini') || this.has('ring:0')), 20000),
            'widget opens', 'no window');
        await sleep(2000);
        return this.window;
    }

    otherWindow(mode) {
        this.other = Gio.Subprocess.new(['/usr/bin/python3', `${env('GT_SRC')}/fullscreen.py`, ...mode], Gio.SubprocessFlags.NONE);
        return this.waitFor(() => global.display.focus_window?.title === 'Movie', 15000);
    }

    top() {
        return global.display.sort_windows_by_stacking(this.windows()).at(-1)?.title;
    }

    async run() {
        await this.setup();

        // --- a widget, not an app window ---
        let main = await this.start();
        check(!main.decorated, 'no system title bar');
        check(this.size() === '236x236', 'small widget size', this.size());
        check(main.is_skip_taskbar(), 'not in the window list or Alt+Tab', main.window_type);
        check(main.is_on_all_workspaces(), 'on every workspace');
        check(!main.is_above(), 'sits on the desktop, not above windows');
        const showDesktop = async () => {
            const at = GLib.get_monotonic_time();
            this.keyboard.notify_keyval(at, Clutter.KEY_Super_L, Clutter.KeyState.PRESSED);
            await this.key(Clutter.KEY_d);
            this.keyboard.notify_keyval(GLib.get_monotonic_time(), Clutter.KEY_Super_L, Clutter.KeyState.RELEASED);
            await sleep(1500);
        };
        await showDesktop();
        check(main.showing_on_its_workspace(), 'stays when the desktop is shown', `${main.minimized} ${main.window_type}`);
        await showDesktop();
        check(this.onScreen() && this.frame.x > 960, 'starts top right, on screen', `${this.frame.x},${this.frame.y}`);
        await this.away();
        check(!this.has('✖') && !this.has('minimise'), 'no buttons until pointed at', this.trace('main').map(c => c.label));
        const presets = this.trace('main').map(c => c.label).filter(l => /^\d+[mh]$/.test(l));
        check([...new Set(presets)].join() === '10m,30m,1h', 'only 10m, 30m and 1h', presets);
        check(this.shownTimes()[0] === '10:00', 'idle ring offers 10 minutes', this.shownTimes());

        // --- one timer ---
        await this.click('ring:0');
        check(this.state.timers[0]?.duration === 600000 && this.phase(this.state.timers[0]) === 'Running',
            'clicking the idle ring starts 10 minutes', JSON.stringify(this.state.timers));
        const before = this.shownTimes().join();
        await sleep(2100);
        check(this.shownTimes().join() !== before, 'countdown moves on screen', before);
        await this.click('ring:0');
        const held = this.remaining(this.state.timers[0]);
        check(this.phase(this.state.timers[0]) === 'Paused', 'clicking the ring pauses');
        await sleep(1500);
        check(this.remaining(this.state.timers[0]) === held, 'paused time holds');
        await this.click('ring:0');
        check(this.phase(this.state.timers[0]) === 'Running', 'clicking again resumes');
        await this.click('ring:0');
        await this.click('reset');
        check(this.phase(this.state.timers[0]) === 'Ready' && this.shownTimes()[0] === '10:00', 'reset', this.shownTimes());
        await this.click('ring:0');
        check(this.phase(this.state.timers[0]) === 'Running', 'start after reset');
        await this.hover('ring:0');
        check(this.has('delete:0'), 'delete appears on hover');
        await this.click('delete:0');
        check(this.state.timers.length === 0, 'delete from the widget');

        // --- presets; the widget grows with the timers ---
        for (const [label, ms] of [['10m', 600000], ['30m', 1800000], ['1h', 3600000]]) {
            await this.click(label);
            check(this.state.timers.at(-1)?.duration === ms, `preset ${label}`, JSON.stringify(this.state.timers));
            await sleep(700);
        }
        check(this.size() === '464x224', 'three side by side', this.size());
        await this.click('1h');
        await this.click('10m');
        await sleep(700);
        check(this.has('ring:4') && !this.has('more'), 'five timers, all shown', this.shownTimes());

        // --- it must not heat the machine ---
        await this.away();
        const still = await this.cpu(() => sleep(5000));
        check(still < 8, 'light while idle', `${still}%`);
        const [mx, my] = this.blank();
        const moving = await this.cpu(async () => {
            for (let i = 0; i < 600; i++) {
                this.pointer.notify_absolute_motion(GLib.get_monotonic_time(), mx + i % 60 - 30, my + i % 7);
                await sleep(5);
            }
        });
        check(moving < 20, 'light while the mouse moves over it', `${moving}%`);
        report.push(`  cpu: idle ${still}%, mouse moving ${moving}%`);

        // --- panel: names, custom times, delete ---
        await this.panel();
        check(this.has('panel') && main.is_above(), 'clicking the widget opens the panel above windows');
        check(this.onScreen(), 'panel on screen');
        await this.clearTimers();
        check(this.state.timers.length === 0, 'delete in the panel', JSON.stringify(this.state.timers));
        await this.custom('laundry', '1h30m');
        check(this.timer('laundry')?.duration === 5400000, 'named custom timer', JSON.stringify(this.state.timers));
        // Enter must leave a field focused, or the next name is read as shortcuts.
        await this.type('milk');
        check(!this.state.muted && !this.state.mini, 'typing on after Enter runs no shortcuts',
            `muted ${this.state.muted} mini ${this.state.mini}`);
        for (let i = 0; i < 6; i++) await this.key(Clutter.KEY_BackSpace);
        await this.custom('oops', 'abc');
        check(!this.timer('oops') && this.has('error'), 'bad time is rejected with a message');
        await this.click('field:time');
        for (let i = 0; i < 6; i++) await this.key(Clutter.KEY_BackSpace);
        await this.type('6s');
        await this.key(Clutter.KEY_Return);
        check(this.timer('oops')?.duration === 6000, 'corrected time is accepted', JSON.stringify(this.timer('oops')));
        await this.click('field:rename', 0);
        await this.key(Clutter.KEY_End);
        await this.type(' day 123 s');
        check(this.state.timers[0].name === 'laundry day 123 s', 'rename while running', this.state.timers[0].name);
        check(this.state.timers.length === 2, 'typing in a name starts no timers');
        const left = this.remaining(this.state.timers[0]);
        await this.click('+1m', 0);
        check(this.remaining(this.state.timers[0]) - left > 55000, 'add a minute to a running timer');
        await this.fold();
        check(!this.has('panel') && !main.is_above(), 'Esc folds back to the desktop');

        // --- alarm ---
        check(await this.waitFor(() => this.at('Dismiss', 0, 'alarm')), 'timer rings');
        await sleep(1500);
        this.alarmChecks('normal');
        check(this.chimes() > 0, 'sound plays');
        const n = this.chimes();
        await sleep(2500);
        check(this.chimes() > n, 'sound repeats', `${n} ${this.chimes()}`);
        const ringingCpu = await this.cpu(() => sleep(3000));
        check(ringingCpu < 8, 'light while ringing', `${ringingCpu}%`);
        report.push(`  cpu: ringing ${ringingCpu}%`);
        await this.shot('alarm');
        await this.click('+5 min', 0, 'alarm');
        check(Math.abs(this.remaining(this.timer('oops')) - 300000) < 3000, 'snooze adds 5 minutes');
        check(await this.waitFor(() => !this.win("Time's up")), 'alarm closes after snooze');
        const quiet = this.chimes();
        await sleep(2200);
        check(this.chimes() === quiet, 'sound stops');

        // --- alarm over a fullscreen app, two at once ---
        await this.output(this.launch(['start', '4s', 'eggs']));
        await this.output(this.launch(['start', '5s', 'pasta']));
        check(await this.otherWindow([]), 'fullscreen app is up');
        check(this.win('Movie').is_fullscreen(), 'it is fullscreen');
        check(await this.waitFor(() => this.at('Dismiss', 1, 'alarm'), 20000), 'two finished timers share one alarm');
        await sleep(1500);
        this.alarmChecks('over fullscreen');
        await this.click('Repeat 00:04', 0, 'alarm');
        check(this.phase(this.timer('eggs')) === 'Running', 'repeat once from the alarm');
        check(await this.waitFor(() => this.trace('alarm').filter(c => c.label === 'Dismiss').length === 1, 3000),
            'the card drops it at once');
        await this.click('Dismiss', 0, 'alarm');
        check(this.phase(this.timer('pasta')) === 'Ready', 'dismiss keeps a named timer', JSON.stringify(this.timer('pasta')));
        check(await this.waitFor(() => this.at('Dismiss', 0, 'alarm') && this.phase(this.timer('eggs')) === 'Ringing'), 'it rings again');
        await sleep(1600);
        await this.key(Clutter.KEY_Escape);
        check(await this.waitFor(() => !this.win("Time's up"), 3000), 'Esc dismisses the alarm');
        this.other.force_exit();
        await sleep(800);

        // --- command line, app icon and taskbar icon ---
        await this.output(this.launch(['start', '30m', 'from', 'terminal']));
        check(await this.waitFor(() => this.timer('from terminal'), 3000), 'command line start');
        const list = await this.output(this.launch(['list']));
        check(list.includes('from terminal') && list.includes('laundry'), 'command line list', list);
        const second = this.launch();
        await this.output(second);
        check(second.get_exit_status() === 0, 'second launch hands over and exits');
        check(await this.waitFor(() => this.has('panel'), 5000), 'and opens the panel');
        await sleep(900);
        await this.type('by icon');
        await this.click('field:time');
        await this.type('20');
        await this.key(Clutter.KEY_Return);
        check(this.timer('by icon')?.duration === 1200000, 'the name box was ready to type in', JSON.stringify(this.state.timers));
        check(main.is_skip_taskbar() && main.is_on_all_workspaces(), 'still a widget');
        await this.fold();
        check(!!this.trayItem(), 'taskbar icon is offered to the desktop');
        this.trayClick();
        check(await this.waitFor(() => this.has('panel'), 5000), 'clicking the taskbar icon opens a new timer');
        await sleep(900);
        await this.type('by tray');
        await this.click('field:time');
        await this.type('25');
        await this.key(Clutter.KEY_Return);
        check(this.timer('by tray')?.duration === 1500000, 'with the name box ready', JSON.stringify(this.state.timers));
        await this.fold();
        await this.trayMenu('New timer…');
        check(await this.waitFor(() => this.has('panel'), 5000), 'the icon\'s "New timer" opens a new timer');
        await sleep(900);
        await this.type('by menu');
        await this.click('field:time');
        await this.type('35');
        await this.key(Clutter.KEY_Return);
        check(this.timer('by menu')?.duration === 2100000, 'with its name box ready', JSON.stringify(this.state.timers));
        await this.fold();

        // --- mute ---
        await this.page('Settings');
        await this.click('Mute');
        check(this.state.muted, 'mute');
        const muted = this.chimes();
        await this.page('Timers');
        await this.custom('silent', '2s');
        await this.waitFor(() => this.at('Dismiss', 0, 'alarm'));
        await sleep(2000);
        check(this.chimes() === muted && !!this.win("Time's up"), 'muted alarm shows without sound');
        await this.click('Dismiss', 0, 'alarm');
        await sleep(600);
        await this.fold();
        check(this.has('muted'), 'the widget shows that sound is off', this.trace('main').map(c => c.label));
        await this.click('muted');
        check(!this.state.muted && !this.has('muted'), 'clicking the mark turns sound on');

        // --- stopwatch keys stay out of Settings ---
        await this.page('Stopwatch');
        await this.page('Settings');
        const watch = JSON.stringify(this.state.stopwatch);
        for (const k of [Clutter.KEY_s, Clutter.KEY_r, Clutter.KEY_space]) await this.key(k);
        check(JSON.stringify(this.state.stopwatch) === watch, 'stopwatch keys do nothing in Settings', watch);

        // --- follows the system theme while running ---
        const desktop = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        desktop.set_string('color-scheme', 'prefer-light');
        check(await this.waitFor(() => this.has('theme:light'), 8000), 'follows the desktop to light');
        desktop.set_string('color-scheme', 'prefer-dark');
        check(await this.waitFor(() => this.has('theme:dark'), 8000), 'and back to dark');
        await this.click('Timers');

        // --- repeating timer ---
        await this.clearTimers();
        await this.custom('again', '8s');
        await this.click('repeat', 0);
        check(this.timer('again')?.repeat, 'repeat is switched on');
        await this.waitFor(() => this.at('Dismiss', 0, 'alarm'), 15000);
        await sleep(500);
        await this.click('Dismiss', 0, 'alarm');
        await sleep(300);
        check(this.phase(this.timer('again')) === 'Running', 'a repeating timer starts over', JSON.stringify(this.timer('again')));
        await this.waitFor(() => this.at('Stop repeating', 0, 'alarm'), 15000);
        await this.click('Stop repeating', 0, 'alarm');
        await sleep(600);
        check(this.phase(this.timer('again')) === 'Ready' && !this.timer('again').repeat,
            'the alarm can end a repeating timer', JSON.stringify(this.timer('again')));
        await this.clearTimers();

        // --- keys ---
        await this.page('Timers');
        await this.type('1');
        await this.type('2');
        await this.type('3');
        check(this.state.timers.map(t => t.duration).join() === '600000,1800000,3600000', 'keys 1 2 3', JSON.stringify(this.state.timers));
        await this.hold(Clutter.KEY_1, 1500);
        check(this.state.timers.length === 4, 'a held key acts once', this.state.timers.length);
        await this.clearTimers();

        // --- stopwatch ---
        await this.click('Stopwatch');
        check(this.shownTimes()[0] === '00:00.00', 'stopwatch starts at zero', this.shownTimes());
        await this.click('Start');
        for (let i = 0; i < 3; i++) { await sleep(500); await this.click('Lap'); }
        check(this.state.stopwatch.laps.length === 3, 'three laps', JSON.stringify(this.state.stopwatch));
        await this.click('Stop');
        const shown = this.shownTimes()[0];
        await sleep(900);
        check(this.shownTimes()[0] === shown, 'stop holds');
        await this.click('Copy laps');
        const clip = await new Promise(r => St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_c, x) => r(x)));
        check(clip?.split('\n').length === 5 && clip.trim().endsWith(shown),
            'copy laps: three, the one under way, and the full total', clip);
        await this.click('Reset');
        check(this.state.stopwatch.laps.length === 0, 'reset laps');
        await this.fold();
        check(this.size() === '236x236', 'small stopwatch widget', this.size());
        await this.click('ring:0');
        check(this.state.stopwatch.started !== null, 'ring starts the stopwatch');
        await sleep(600);
        await this.click('Lap');
        check(this.state.stopwatch.laps.length === 1, 'lap from the widget');
        await this.click('ring:0');
        check(this.state.stopwatch.started === null, 'ring stops it');
        await this.click('Reset');
        await this.click('Timers');
        check(!this.state.stopwatch_tab, 'back to the timers from the widget');

        // --- drag, and click straight after ---
        const a = this.frame;
        const [x0, y0] = this.blank();
        await this.move(x0, y0);
        await this.press(Clutter.ButtonState.PRESSED);
        for (let i = 1; i <= 8; i++) await this.move(x0 - i * 40, y0 + i * 12);
        await this.press(Clutter.ButtonState.RELEASED);
        await sleep(1200);
        const b = this.frame;
        check(a.x - b.x > 200 && b.y - a.y > 50, 'drag moves the widget', `${a.x},${a.y} -> ${b.x},${b.y}`);
        const saved = this.state.anchor;
        const cornerOf = r => [saved.right ? r.x + r.width : r.x, saved.bottom ? r.y + r.height : r.y];
        check(Math.abs(cornerOf(b)[0] - saved.x) <= 2 && Math.abs(cornerOf(b)[1] - saved.y) <= 2,
            'position is saved', `${JSON.stringify(saved)} ${b.x},${b.y} ${b.width}x${b.height}`);
        check(!this.has('panel'), 'dragging does not open the panel');
        await this.panel();
        check(this.has('panel'), 'one click right after a drag works');
        await this.fold();

        // --- every corner: growing and unfolding stay on screen ---
        const corners = [['top left', 10, 40], ['top right', 1600, 40], ['bottom left', 10, 810], ['bottom right', 1600, 810]];
        for (const [name, x, y] of corners) {
            main.move_frame(true, x, y);
            await sleep(1200);
            const t = this.frame;
            await this.click('10m');
            await sleep(500);
            await this.click('30m');
            await sleep(900);
            check(this.onScreen(), `${name}: two timers on screen`);
            await this.panel();
            check(this.onScreen(), `${name}: panel on screen`);
            await this.click('✖', 0);
            await this.click('✖', 0);
            await this.fold();
            const q = this.frame;
            check(Math.abs(q.x - t.x) <= 3 && Math.abs(q.y - t.y) <= 3, `${name}: back to the same spot`, `${t.x},${t.y} -> ${q.x},${q.y}`);
        }
        main.move_frame(true, 700, 300);
        await sleep(900);

        // --- desktop layer and keep on top ---
        check(await this.otherWindow(['window']), 'another window has focus');
        await sleep(800);
        check(this.top() === 'Movie', 'other windows cover the widget', this.top());
        const count = this.state.timers.length;
        await this.click('10m');
        check(this.state.timers.length === count + 1, 'one click on the unfocused widget', `${count} ${this.state.timers.length}`);
        check(this.top() === 'Movie' || !main.is_above(), 'using it does not raise it above windows');
        await this.page('Settings');
        await this.click('On top');
        await this.fold();
        check(this.state.pinned && main.is_above(), 'Keep on top holds it above');
        await this.page('Settings');
        await this.click('On top');
        await this.fold();
        this.other.force_exit();
        await sleep(600);

        // --- minimise ---
        const home = this.frame;
        await this.hover('ring:0');
        await this.click('minimise');
        await sleep(900);
        let m = this.frame;
        check(this.state.mini && this.has('mini') && m.width < 260 * this.zoom && m.height < 100 * this.zoom,
            'minimises to a small strip', `${m.width}x${m.height}`);
        check(m.x + m.width >= 1915 && m.y + m.height >= 1070 && this.onScreen(), 'at the bottom right', `${m.x},${m.y} ${m.width}x${m.height}`);
        check(main.is_above(), 'the times stay visible above windows');
        check(this.shownTimes().length === this.state.timers.length, 'one line per timer', this.shownTimes());
        await this.shot('mini');
        await this.output(this.launch(['start', '3s', 'while small']));
        check(await this.waitFor(() => this.at('Dismiss', 0, 'alarm'), 15000), 'alarm while minimised');
        await sleep(400);
        await this.click('Dismiss', 0, 'alarm');
        await sleep(900);
        check(this.state.mini && this.has('mini'), 'and it stays minimised');
        await this.tap(this.frame.x + this.frame.width / 2, this.frame.y + this.frame.height / 2);
        await sleep(1000);
        m = this.frame;
        check(!this.state.mini && Math.abs(m.x - home.x) <= 3 && Math.abs(m.y - home.y) <= 3 && !main.is_above(),
            'click restores the widget where it was', `${home.x},${home.y} -> ${m.x},${m.y}`);
        await this.type('h');
        await sleep(900);
        check(this.state.mini, 'the H key minimises');
        await this.type('h');
        await sleep(900);
        check(!this.state.mini, 'and restores');

        // --- settings ---
        await this.page('Settings');
        check(this.onScreen(), 'settings on screen');
        await this.click('Light');
        check(this.state.settings.theme === 'Light', 'light theme');
        await this.click('swatch:Blue');
        check(this.state.settings.accent === 1, 'accent colour');
        await this.shot('settings-light');
        await this.click('Dark');
        await this.click('clear+');
        await this.click('clear+');
        check(this.state.settings.transparency === 20, 'transparency', this.state.settings.transparency);
        await this.click('clear-');
        check(this.state.settings.transparency === 10, 'less transparency');
        const rang = this.chimes();
        await this.click('Bell');
        await sleep(300);
        check(this.state.settings.sound === 'Bell' && this.chimes() > rang, 'choosing a sound plays it');
        await this.click('vol-');
        check(this.state.settings.volume === 60, 'volume');
        await this.click('font');
        await this.click('field:font');
        await this.type('ubuntu');
        const font = this.trace('main').map(c => c.label).find(l => l.startsWith('font:Ubuntu'));
        check(!!font, 'fonts can be searched', this.trace('main').map(c => c.label));
        if (font) await this.click(font);
        check(this.state.settings.font.startsWith('Ubuntu'), 'font choice', this.state.settings.font);
        await this.click('font');
        const small = this.frame.width;
        await this.click('size+');
        await sleep(900);
        // The panel waits for the pointer to leave, so a second click still hits +.
        const heldWidth = this.frame.width;
        await this.press(Clutter.ButtonState.PRESSED);
        await this.press(Clutter.ButtonState.RELEASED);
        await sleep(900);
        check(this.state.settings.scale === 150 && this.state.settings.accent === 1 && this.frame.width === heldWidth,
            'size + twice without moving', JSON.stringify(this.state.settings));
        await this.click('size-');
        await this.away();
        await sleep(900);
        check(this.state.settings.scale === 125 && this.frame.width > small * 1.2 && this.onScreen(), 'larger size',
            `${small} -> ${this.frame.width}`);
        await this.click('size+');
        await this.away();
        await sleep(600);
        await this.click('size+');
        await this.away();
        await sleep(900);
        check(this.state.settings.scale === 175 && this.onScreen(), 'largest size still fits', `${this.frame.height}`);
        for (let i = 0; i < 4; i++) {
            await this.click('size-');
            await this.away();
            await sleep(600);
        }
        await sleep(900);
        check(this.state.settings.scale === 75 && this.frame.width < small, 'smallest size', this.state.settings.scale);
        await this.fold();
        check(Math.abs(this.frame.x + this.frame.width - (home.x + home.width)) < 260, 'widget stays in its corner');
        await this.page('Settings');
        await this.click('Tray icon');
        check(!this.state.settings.tray && await this.waitFor(() => !this.trayItem(), 3000), 'taskbar icon can be hidden');
        await this.click('Tray icon');
        check(await this.waitFor(() => this.trayItem(), 3000), 'and shown again');
        await this.click('Reset to defaults');
        check(this.state.settings.scale === 100 && this.state.settings.theme === 'Auto' && this.state.settings.font === 'Inter' &&
            this.state.settings.accent === 0, 'reset to defaults', JSON.stringify(this.state.settings));

        // --- start at login ---
        const login = `${env('XDG_CONFIG_HOME')}/autostart/sumtimer.desktop`;
        await this.click('At login');
        check(read(login).includes('Exec='), 'writes the autostart entry', read(login));
        await this.click('At login');
        check(read(login) === '', 'and removes it');

        // --- quit, restore, overdue ---
        await this.clearTimers();
        await this.custom('overdue', '8s');
        await this.click('Quit');
        check(this.has('Quit anyway'), 'quit warns while timers run');
        await this.click('Cancel');
        check(!this.has('Quit anyway') && !!this.window, 'cancel keeps it open');
        await this.click('Quit');
        await this.click('Quit anyway');
        check(await this.waitFor(() => !this.window, 4000), 'quit closes it');
        const kept = this.state;
        await sleep(9000);
        this.proc = this.launch();
        check(await this.waitFor(() => this.at('Dismiss', 0, 'alarm'), 20000), 'timer that ran out while closed rings on reopen');
        check(this.state.timers.length === kept.timers.length, 'timers restored');
        await this.click('Dismiss', 0, 'alarm');

        // --- damaged state file ---
        await this.quit();
        GLib.file_set_contents(`${DATA}/state.json`, '{nonsense');
        await this.start();
        check(read(`${DATA}/state.json.bad`) === '{nonsense', 'damaged file kept aside');

        // --- as many timers as the screen holds ---
        for (const [n, layout] of [[8, 'Grid'], [24, 'Grid'], [40, 'Grid'], [120, 'Grid'], [8, 'Row'], [30, 'Row'], [8, 'List'], [40, 'List'], [200, 'List']]) {
            await this.quit();
            this.seed({timers: this.many(n), settings: {layout}});
            await this.start();
            const shownRings = this.trace('main').filter(c => c.label.startsWith('ring:')).length;
            const all = layout === 'Row' ? n <= 8 : n <= 40;
            check(this.onScreen(), `${n} timers, ${layout}: on screen`, `${this.frame.width}x${this.frame.height}`);
            check(all ? shownRings === n : shownRings < n && this.has('more'), `${n} timers, ${layout}: ${all ? 'all shown' : 'the rest counted'}`, shownRings);
        }

        // --- nothing counting: the widget rests, yet still hears and rings ---
        await this.quit();
        this.seed({});
        await this.start();
        await this.away();
        await sleep(3000);
        const resting = await this.cpu(() => sleep(5000));
        check(resting < 1.5, 'near nothing with no timers', `${resting}%`);
        await this.output(this.launch(['start', '3s', 'later']));
        check(await this.waitFor(() => this.at('Dismiss', 0, 'alarm'), 20000), 'a timer asked of a resting widget rings');
        await this.click('Dismiss', 0, 'alarm');

        // --- the size setting must not move the saved corner at start ---
        for (const scale of [75, 125]) {
            await this.quit();
            const anchor = {x: 1500, y: 80, right: true, bottom: false};
            this.seed({anchor, settings: {scale}});
            await this.start();
            await sleep(3000);
            check(JSON.stringify(this.state.anchor) === JSON.stringify(anchor), `corner kept at size ${scale}`,
                JSON.stringify(this.state.anchor));
        }
        await this.quit();
        this.seed({});
        await this.start();

        // --- hidden ---
        await this.custom('unseen', '6s');
        await this.click('Quit');
        await this.click('Hide');
        check(await this.waitFor(() => !this.window, 4000), 'Hide takes the widget away');
        check(await this.waitFor(() => this.win("Time's up") && this.at('Dismiss', 0, 'alarm'), 20000),
            'a hidden widget still rings');
        await this.click('Dismiss', 0, 'alarm');

        // --- a half-typed timer outlives an alarm ---
        await this.quit();
        this.seed({});
        await this.start();
        await this.panel();
        await this.click('field:name');
        await this.type('half');
        await this.output(this.launch(['start', '2s', 'bell']));
        check(await this.waitFor(() => this.at('Dismiss', 0, 'alarm'), 20000), 'alarm over an open panel');
        await sleep(1500);
        await this.click('Dismiss', 0, 'alarm');
        await sleep(1500);
        check(this.has('panel'), 'the panel is still open after the alarm');
        await this.click('field:time');
        await this.type('25');
        await this.key(Clutter.KEY_Return);
        check(this.timer('half')?.duration === 1500000, 'the half-typed name is still there', JSON.stringify(this.state.timers));

        // --- the mute mark stays clear of other buttons ---
        await this.quit();
        this.seed({muted: true, timers: this.many(3)});
        await this.start();
        await this.hover('ring:2');
        const gap = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
        const mark = this.at('muted'), others = ['minimise', 'delete:2'].map(l => this.at(l)).filter(Boolean);
        check(!!mark && others.length > 0 && others.every(o => gap(mark, o) > 20), 'mute mark overlaps no button',
            JSON.stringify([mark, others]));

        // --- `start` with no widget open ---
        await this.quit();
        this.seed({});
        const asked = Date.now();
        const caller = this.launch(['start', '3s', 'solo']);
        await this.output(caller);
        check(caller.get_successful() && Date.now() - asked < 4000, 'start gives the terminal back', `${Date.now() - asked} ms`);
        check(await this.waitFor(() => this.window, 20000), 'and opens the widget by itself');
        check(await this.waitFor(() => this.at('Dismiss', 0, 'alarm'), 20000), 'and it rings');
        await sleep(800);
        await this.click('Dismiss', 0, 'alarm');
        // Not the test's child: end it by its window's process.
        if (this.window) GLib.spawn_command_line_sync(`kill ${this.window.get_pid()}`);
        await this.waitFor(() => !this.window, 4000);
    }

    // Share of one processor the app used while `during` ran.
    async cpu(during) {
        const pid = this.proc.get_identifier();
        const ticks = () => read(`/proc/${pid}/stat`).split(') ')[1].split(' ').slice(11, 13).reduce((a, b) => a + +b, 0);
        const from = ticks(), start = Date.now();
        await during();
        return (ticks() - from) * 1000 / (Date.now() - start);
    }

    // Two 2560x1440 monitors and a second workspace.
    async multi() {
        await this.setup();
        const long = 'a very long timer name, forty characters';
        const main = await this.start();
        check(global.display.get_n_monitors() === 2, 'two monitors', global.display.get_n_monitors());
        main.move_frame(true, 2560 + 900, 300);
        await sleep(1500);
        check(main.get_monitor() === 1, 'widget on the second monitor', this.frame.x);
        await this.hover('ring:0');
        await this.click('minimise');
        await sleep(900);
        check(main.get_monitor() === 1 && this.frame.x + this.frame.width >= 5110, 'minimises to that monitor\'s corner', this.frame.x);
        await this.tap(this.frame.x + this.frame.width / 2, this.frame.y + this.frame.height / 2);
        await sleep(900);
        const manager = global.workspace_manager;
        while (manager.n_workspaces < 2) manager.append_new_workspace(false, global.get_current_time());
        await this.otherWindow(['window']);
        this.win('Movie').change_workspace_by_index(1, false);
        manager.get_workspace_by_index(1).activate(global.get_current_time());
        await sleep(1500);
        for (const name of ['one', 'two', 'three', 'four', long]) await this.output(this.launch(['start', '2s', name]));
        check(await this.waitFor(() => this.at('Dismiss', 4, 'alarm'), 20000), 'five finished timers on one alarm');
        await sleep(2000);
        const a = this.win("Time's up");
        check(!!a && a.located_on_workspace(manager.get_active_workspace()), 'alarm on the workspace in use');
        check(!!a && a.get_monitor() === 1, 'alarm on the widget\'s monitor', a?.get_monitor());
        const dim = this.win("Time's up (other screen)");
        check(!!dim && dim.get_monitor() !== a.get_monitor(), 'the other monitor dims too', `${dim?.get_monitor()} ${a?.get_monitor()}`);
        this.alarmChecks('second workspace');
        await this.shot('multi-alarm');
        await this.click('Dismiss all   (Esc)', 0, 'alarm');
        check(await this.waitFor(() => !this.win("Time's up") && !this.win("Time's up (other screen)"), 4000), 'all dismissed');
    }

    // Poses the widget in each state for screenshots.
    async look() {
        await this.setup();
        const at = Date.now();
        const run = (ms, left, name) => ({id: 0, name, duration: ms, span: ms, phase: {Running: {deadline: at + left}}});
        const trio = [run(600000, 221000, 'Tea'), run(1800000, 1325000, 'Bread'), run(3600000, 3135000, 'Focus')];
        const watch = {stopwatch_tab: true, stopwatch: {acc: 83450, started: null, laps: [41000, 42450]}};
        const poses = {
            empty: {}, one: {timers: [run(1800000, 1325000, '30m timer')]},
            two: {timers: trio.slice(1)}, three: {timers: trio},
            eight: {timers: this.many(8)}, lots: {timers: this.many(24)},
            row: {timers: this.many(5), settings: {layout: 'Row'}},
            list: {timers: this.many(5), settings: {layout: 'List'}},
            light: {timers: trio, settings: {theme: 'Light', accent: 1}},
            clear: {timers: trio, settings: {transparency: 60}},
            stopwatch: watch, mini: {timers: trio, mini: true},
        };
        const pose = async (name, book) => {
            (book.timers ?? []).forEach((t, i) => (t.id = i + 1));
            this.seed({anchor: {x: 1500, y: 80, right: true, bottom: false}, ...book});
            await this.start();
            await this.away();
        };
        const snap = async (name, w = this.window) => {
            await this.shot(`look-${name}`);
            const r = w.get_frame_rect();
            GLib.file_set_contents(`${OUT}/look-${name}.rect`, `${r.x} ${r.y} ${r.width} ${r.height}`);
        };
        for (const [name, book] of Object.entries(poses)) {
            await pose(name, book);
            await snap(name);
            await this.quit();
        }
        await pose('muted', {timers: trio, muted: true});
        await this.hover('ring:2');
        await snap('muted');
        await this.quit();
        await pose('hover', {timers: trio.slice(1)});
        await this.hover('ring:0');
        await snap('hover');
        await this.panel();
        await sleep(600);
        await snap('panel');
        await this.click('Settings');
        await snap('settings');
        await this.click('font');
        await sleep(600);
        await snap('fonts');
        await this.quit();
        for (const [name, book] of [
            ['settings-light', {settings: {theme: 'Light'}}],
            ['panel-stopwatch', watch],
        ]) {
            await pose(name, book);
            await this.panel();
            if (name === 'settings-light') await this.click('Settings');
            await snap(name);
            await this.quit();
        }
        await pose('panel-full', {timers: [...trio, {id: 0, name: 'Laundry', duration: 5400000, span: 5400000, repeat: true,
            phase: {Paused: {remaining: 3000000}}}]});
        await this.panel();
        await this.click('field:time');
        await this.type('abc');
        await this.key(Clutter.KEY_Return);
        await this.click('Quit');
        await sleep(500);
        await snap('panel-full');
        check(this.frame.y + this.frame.height <= global.screen_height + 2, 'a full panel stays on the screen', `${this.frame.y}+${this.frame.height}`);
        await this.quit();
        for (const [name, names, theme] of [['alarm-one', ['Tea'], 'Dark'], ['alarm-three', ['Tea', 'Pasta', 'a very long timer name, forty characters'], 'Dark'],
            ['alarm-light', ['Tea'], 'Light']]) {
            this.seed({timers: names.map((n, i) => ({id: i + 1, name: n, duration: 600000, phase: {Ringing: {since: Date.now()}}})),
                settings: {theme}});
            this.proc = this.launch();
            await this.waitFor(() => this.win("Time's up") && this.at('card:min', 0, 'alarm'), 20000);
            await sleep(2000);
            await this.shot(`look-${name}`);
            const [x0, y0] = this.at('card:min', 0, 'alarm'), [x1, y1] = this.at('card:max', 0, 'alarm');
            GLib.file_set_contents(`${OUT}/look-${name}.rect`, `${Math.round(x0) - 20} ${Math.round(y0) - 20} ${Math.round(x1 - x0) + 40} ${Math.round(y1 - y0) + 40}`);
            await this.quit();
        }
    }
}
