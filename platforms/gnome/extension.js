import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {decodeFrame, MAX_PACKET} from './protocol.js';
import {selectHabitat} from './monitor-layout.js';
import {parseColony, ORIGINAL} from './colonies.js';

// Keep the previous child shutdown alive across disable/enable, preventing two
// processes from opening the same checkpoint. All IO is asynchronous.
let retirement = Promise.resolve();

function readChunk(stream, size, cancel) {
    return new Promise((resolve, reject) => {
        stream.read_bytes_async(size, GLib.PRIORITY_DEFAULT, cancel, (s, res) => {
            try { resolve(s.read_bytes_finish(res).get_data()); }
            catch (e) { reject(e); }
        });
    });
}
async function exact(stream, size, cancel) {
    const out = new Uint8Array(size);
    let offset = 0;
    while (offset < size) {
        const part = await readChunk(stream, Math.min(size - offset, 256 * 1024), cancel);
        if (!part.length) {
            if (!offset) return null;
            throw new Error('APF1 truncated stream');
        }
        out.set(part, offset);
        offset += part.length;
    }
    return out;
}
function retire(session) {
    if (!session) return Promise.resolve();
    session.cancel.cancel();
    return new Promise(resolve => {
        // EOF on stdin requests graceful save. No synchronous pipe reads or waits.
        try {
            const stdin = session.proc.get_stdin_pipe();
            stdin.close_async(GLib.PRIORITY_DEFAULT, null, (s, result) => {
                try { s.close_finish(result); } catch (_) { /* child already exited */ }
            });
        } catch (_) { /* child already exited */ }
        let timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 8000, () => {
            timer = 0;
            try { session.proc.force_exit(); } catch (_) { /* already exited */ }
            return GLib.SOURCE_REMOVE;
        });
        session.proc.wait_async(null, (p, result) => {
            if (timer) { GLib.Source.remove(timer); timer = 0; }
            try { p.wait_finish(result); } catch (_) { /* already exited */ }
            resolve();
        });
    });
}

export default class AranhaPet extends Extension {
    enable() {
        this._active = true;
        this._generation = (this._generation ?? 0) + 1;
        this._session = null;
        this._settings = this.getSettings();
        this._signals = [];
        this._actors = new Map();
        this._context = global.stage.context.get_backend().get_cogl_context();
        this._group = new Clutter.Actor({reactive: false, clip_to_allocation: true, layout_manager: new Clutter.FixedLayout()});
        this._layers = [0, 1, 2].map(() => {
            const layer = new Clutter.Actor({reactive: false, layout_manager: new Clutter.FixedLayout()});
            this._group.add_child(layer);
            return layer;
        });
        this._group.hide();
        Main.layoutManager.addTopChrome(this._group, {affectsStruts: false, affectsInputRegion: false, trackFullscreen: false});
        this._listen(Main.layoutManager, 'monitors-changed', () => this._scheduleRestart());
        this._listen(global.display, 'workareas-changed', () => this._scheduleRestart());
        this._listen(Main.overview, 'showing', () => this._visibility());
        this._listen(Main.overview, 'hidden', () => this._visibility());
        this._listen(Main.sessionMode, 'updated', () => this._visibility());
        this._listen(global.display, 'in-fullscreen-changed', () => this._visibility());
        for (const key of ['pixels-per-mm', 'fps', 'monitor-mode', 'active-colony'])
            this._listen(this._settings, `changed::${key}`, () => this._scheduleRestart());
        for (const key of ['show-insects', 'show-water', 'show-patches', 'show-corpses'])
            this._listen(this._settings, `changed::${key}`, () => this._filter());
        this._scheduleRestart();
    }
    _listen(obj, signal, cb) { this._signals.push([obj, obj.connect(signal, cb)]); }
    _scheduleRestart() {
        if (!this._active) return;
        if (this._restartId) GLib.Source.remove(this._restartId);
        this._restartId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
            this._restartId = 0;
            this._restart().catch(e => console.error(`[AranhaPet] ${e.stack ?? e}`));
            return GLib.SOURCE_REMOVE;
        });
    }
    _clear() {
        for (const entry of this._actors.values()) entry.actor.destroy();
        this._actors.clear();
    }
    async _restart() {
        const generation = ++this._generation;
        const previous = this._session;
        this._session = null;
        this._clear();
        this._group.hide();
        if (previous) retirement = Promise.all([retirement, retire(previous)]).then(() => undefined);
        await retirement;
        if (!this._active || generation !== this._generation) return;
        const monitors = Main.layoutManager.monitors;
        const areas = monitors.map((m, index) => {
            const a = Main.layoutManager.getWorkAreaForMonitor(index);
            return {index, x: a.x, y: a.y, width: a.width, height: a.height};
        });
        const selection = selectHabitat(areas, Main.layoutManager.primaryIndex, this._settings.get_string('monitor-mode'));
        this._monitorIndices = selection?.indices ?? [];
        if (!selection) {
            console.warn('[AranhaPet] Monitor selecionado indisponível; simulação pausada.');
            return;
        }
        if (selection.reason) console.warn(`[AranhaPet] ${selection.reason}`);
        const area = selection.area;
        console.log(`[AranhaPet] monitores ${selection.indices.join(',')}; área ${area.x},${area.y} ${area.width}x${area.height}`);
        this._area = area;
        this._group.set_position(area.x, area.y);
        this._group.set_size(area.width, area.height);
        for (const layer of this._layers) { layer.set_position(0, 0); layer.set_size(area.width, area.height); }
        const root = GLib.build_filenamev([GLib.get_user_data_dir(), 'aranhapet']);
        const colony = parseColony(this._settings.get_string('active-colony')) ?? parseColony(ORIGINAL);
        const state = GLib.build_filenamev([GLib.get_user_state_dir(), 'aranhapet', colony.file]);
        const binary = GLib.build_filenamev([root, 'aranhapet-desktop']);
        const fps = this._settings.get_int('fps') === 30 ? '30' : '60';
        const argv = [binary, '--root', root, '--state', state, '--width', `${Math.floor(area.width)}`, '--height', `${Math.floor(area.height)}`, '--scale', `${this._settings.get_double('pixels-per-mm')}`, '--fps', fps, '--population', colony.counts.join(','), '--control-stdin'];
        const proc = Gio.Subprocess.new(argv, Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE);
        const session = {proc, cancel: new Gio.Cancellable(), tick: null};
        this._session = session;
        this._read(session).catch(e => {
            if (this._session !== session) return;
            console.error(`[AranhaPet] ${e.stack ?? e}`);
            this._session = null;
            this._clear();
            this._group.hide();
            retirement = Promise.all([retirement, retire(session)]).then(() => undefined);
        });
    }
    async _read(session) {
        const stream = session.proc.get_stdout_pipe();
        while (this._active && this._session === session) {
            const header = await exact(stream, 4, session.cancel);
            if (!header) throw new Error('runtime encerrou; consulte journalctl --user');
            const size = new DataView(header.buffer).getUint32(0, true);
            if (size < 24 || size > MAX_PACKET) throw new Error('APF1 packet limit');
            const payload = await exact(stream, size, session.cancel);
            if (!payload) throw new Error('APF1 missing payload');
            if (!this._active || this._session !== session) return;
            const frame = decodeFrame(payload);
            if (session.tick !== null && frame.tick <= session.tick) throw new Error('APF1 non-monotonic tick');
            session.tick = frame.tick;
            if (this._canPresent()) this._present(frame);
            else this._group.hide();
        }
    }
    _present(frame) {
        const seen = new Set();
        // All positions share the same physical coordinate system. The runtime
        // chooses the scale; the shell only centers its transparent scene.
        const cx = this._area.width / 2, cy = this._area.height / 2;
        for (const s of frame.sprites) {
            seen.add(s.key);
            let entry = this._actors.get(s.key);
            if (!entry) {
                const actor = new Clutter.Actor({reactive: false});
                const layer = s.kind === 1 ? 2 : s.kind === 2 ? 1 : 0;
                this._layers[layer].add_child(actor);
                const content = St.ImageContent.new_with_preferred_size(s.w, s.h);
                actor.set_content(content);
                entry = {actor, kind: s.kind, content, w: 0, h: 0};
                this._actors.set(s.key, entry);
            }
            entry.flags = s.flags;
            entry.actor.set_position(Math.round(cx + s.x), Math.round(cy + s.y));
            if (entry.w !== s.w || entry.h !== s.h) {
                entry.actor.set_size(s.w, s.h);
                entry.w = s.w; entry.h = s.h;
            }
            // tiny-skia produces premultiplied RGBA; no PNG encode/decode or disk frames.
            if (!entry.content.set_data(this._context, s.pixels, Cogl.PixelFormat.RGBA_8888_PRE, s.w, s.h, s.w * 4))
                throw new Error('Cogl texture upload failed');
        }
        for (const [key, entry] of this._actors) {
            if (!seen.has(key)) { entry.actor.destroy(); this._actors.delete(key); }
        }
        this._filter();
        this._group.visible = this._canPresent();
    }
    _filter() {
        if (!this._active) return;
        for (const entry of this._actors.values()) {
            const visible = (entry.kind === 1 && (entry.flags !== 1 || this._settings.get_boolean('show-corpses'))) || (entry.kind === 2 && this._settings.get_boolean('show-insects')) || (entry.kind === 3 && this._settings.get_boolean('show-water')) || (entry.kind === 4 && this._settings.get_boolean('show-patches'));
            entry.actor.visible = visible;
        }
    }
    _canPresent() {
        const monitors = Main.layoutManager.monitors;
        const visible = this._monitorIndices?.length && this._monitorIndices.every(i => monitors[i] && !monitors[i].inFullscreen);
        return Boolean(this._active && this._session && this._session.tick !== null && visible && !Main.overview.visible && !Main.sessionMode.isLocked);
    }
    _visibility() {
        if (!this._active || !this._group) return;
        // When returning from overview/fullscreen, the next complete packet
        // will refresh all actors before making the group visible again.
        if (!this._canPresent()) this._group.hide();
    }
    disable() {
        this._active = false;
        ++this._generation;
        if (this._restartId) { GLib.Source.remove(this._restartId); this._restartId = 0; }
        for (const [obj, id] of this._signals) obj.disconnect(id);
        this._signals = [];
        const session = this._session;
        this._session = null;
        if (session) retirement = Promise.all([retirement, retire(session)]).then(() => undefined);
        this._clear();
        Main.layoutManager.removeChrome(this._group);
        this._group.destroy();
        this._group = null;
        this._layers = null;
        this._context = null;
        this._settings = null;
    }
}
