import { analyse, colorOf, detectTempo, makePeaks, skipSilence, type Analysis, type Peaks } from './analysis';
import { amplify, encodeWav, engine, peakOf } from './audio';
import { pack, unpack } from './bundle';
import { placeName, type Timing } from './grid';
import { CHAINS, fillOrder, MAX_CHAINS } from './keys';
import { aboutUnread, blankProject, newPad, readProject } from './project';
import { splitQuick, splitWithModel, type Progress, type Stems } from './stems';
import { volumesIn } from './stems/mend';
import { store } from './storage';
import type { Clip, Light, Pad, PageId, Project, Settings, Source } from './types';
import { baseName, breathe, plural, uid } from './util';

const SETTINGS_KEY = 'tapdeck.settings';
const defaults: Settings = {
  keyset: 'harbour', room: 'auto', volume: 0.9, legends: 'letters', glow: 0.8, divisor: 4, keylights: false, keyRoute: 'auto', keyBrightness: 1, keyBase: 0.22, updates: true,
  soft: typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches,
};

function readSettings(): Settings {
  try {
    return { ...defaults, ...JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? '{}') };
  } catch {
    return defaults;
  }
}

function readLegends(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem('tapdeck.legends') ?? '{}');
  } catch {
    return {};
  }
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

interface Toast {
  id: number;
  text: string;
  bad: boolean;
}

interface Confirm {
  title: string;
  body: string;
  action: string;
  run: () => void;
}

/** What a right click offers. */
interface Menu {
  title: string;
  x: number;
  y: number;
  /** `apart` starts a new group. */
  items: { name: string; key?: string; bad?: boolean; apart?: boolean; run: () => void }[];
}

class App {
  page = $state<PageId>('library');
  projects = $state<Project[]>([]);
  /** Projects that are there but can't be opened. */
  unread = $state<{ name: string; newer: boolean }[]>([]);
  ready = $state(false);
  project = $state<Project>();
  chain = $state(0);
  selectedKey = $state<string>();
  selectedClips = $state<string[]>([]);
  settings = $state<Settings>(readSettings());
  /** What the user's own layout prints on each key, learned as they type. */
  legends = $state<Record<string, string>>(readLegends());
  busy = $state<string>();
  toasts = $state<Toast[]>([]);
  confirm = $state<Confirm>();
  menu = $state.raw<Menu>();
  saving = $state<'saved' | 'saving' | 'failed'>('saved');
  /** Changes when decoded audio changes, so views can redraw. */
  audioVersion = $state(0);

  /** The timing and clips are open under the tracks in Chop. */
  tools = $state(true);
  /** Tracks silenced or singled out in Chop. It's only for listening, so it isn't saved. */
  muted = $state<string[]>([]);
  solo = $state<string[]>([]);

  /** Whether a track can be heard in Chop. */
  hears(source: string) {
    const solo = this.soloed();
    return solo.length ? solo.includes(source) : !this.muted.includes(source);
  }
  /** Without those that were removed. */
  private soloed() {
    return this.solo.filter((id) => this.project?.sources.some((s) => s.id === id));
  }
  toggleMute(source: string) {
    this.muted = this.muted.includes(source) ? this.muted.filter((id) => id !== source) : [...this.muted, source];
  }
  /** Only this one plays, so it takes over from another. `add` keeps the others as well. */
  toggleSolo(source: string, add = false) {
    const solo = this.soloed();
    const on = solo.includes(source);
    if (add) this.solo = on ? solo.filter((id) => id !== source) : [...solo, source];
    else this.solo = on && solo.length === 1 ? [] : [source];
  }

  /** Set by a page that wants first say on key presses. Returns true if it used the press. */
  keyTap: ((code: string, shift: boolean) => boolean) | undefined;

  analyses = new Map<string, Analysis>();
  peaks = new Map<string, Peaks>();
  /** Songs already taken apart, kept until the project closes. */
  stems = new Map<string, { parts: Stems; quick: boolean }>();
  /** The stage fills the whole screen. */
  full = $state(false);
  splitting = $state<{ source: string; quick: boolean } & Progress>();
  private stopper?: AbortController;

  private past: string[] = [];
  private future: string[] = [];
  private present = '';
  canUndo = $state(false);
  canRedo = $state(false);
  private timer?: ReturnType<typeof setTimeout>;
  private writing: Promise<void> = Promise.resolve();
  /** Changes that could not be written, by project id. */
  private unsaved = new Map<string, { copy: Project; json: string }>();

  clipById = $derived(new Map((this.project?.clips ?? []).map((c) => [c.id, c])));
  /** Clip id to the first place it sits on the keyboard. */
  placed = $derived.by(() => {
    const out = new Map<string, { chain: number; code: string }>();
    this.project?.chains.forEach((pads, chain) => {
      for (const code in pads) for (const id of pads[code].clips) if (!out.has(id)) out.set(id, { chain, code });
    });
    return out;
  });

  async start() {
    try {
      const raw = await store.list();
      this.projects = raw
        .flatMap((r) => {
          try {
            return [readProject(r)];
          } catch {
            this.unread.push(aboutUnread(r));
            return [];
          }
        })
        .sort((a, b) => b.updatedAt - a.updatedAt);
    } catch (e) {
      this.toast(`Your projects could not be read: ${message(e)}`, true);
    }
    this.ready = true;
  }

  toast(text: string, bad = false) {
    const id = Date.now() + Math.random();
    this.toasts.push({ id, text, bad });
    setTimeout(() => (this.toasts = this.toasts.filter((t) => t.id !== id)), bad ? 7000 : 3200);
  }

  ask(confirm: Confirm) {
    this.confirm = confirm;
  }

  saveSettings() {
    engine.volume = this.settings.volume;
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(this.settings));
    } catch {
      /* private window */
    }
  }

  learnLegend(code: string, key: string) {
    if (key.length !== 1 || key === ' ') return;
    const label = key.toUpperCase();
    if (this.legends[code] === label) return;
    this.legends[code] = label;
    try {
      localStorage.setItem('tapdeck.legends', JSON.stringify(this.legends));
    } catch {
      /* private window */
    }
  }

  // Undo and saving

  /** Call after every change to the project. */
  commit() {
    const p = this.project;
    if (!p) return;
    p.updatedAt = Date.now();
    const next = JSON.stringify(p);
    if (this.present) this.past.push(this.present);
    if (this.past.length > 80) this.past.shift();
    this.present = next;
    this.future = [];
    this.flags();
    this.queueSave();
  }

  undo() {
    this.travel(this.past, this.future);
  }

  redo() {
    this.travel(this.future, this.past);
  }

  private travel(from: string[], to: string[]) {
    const json = from.pop();
    if (!json) return;
    to.push(this.present);
    this.present = json;
    this.project = JSON.parse(json) as Project;
    this.chain = Math.min(this.chain, this.project.chains.length - 1);
    this.selectedClips = this.selectedClips.filter((id) => this.clipById.has(id));
    this.flags();
    this.queueSave();
  }

  private flags() {
    this.canUndo = this.past.length > 0;
    this.canRedo = this.future.length > 0;
  }

  private queueSave() {
    this.saving = 'saving';
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), 500);
  }

  /** Writes any unsaved change now. */
  flush(): Promise<void> {
    clearTimeout(this.timer);
    this.timer = undefined;
    const p = this.project;
    if (!p || this.saving === 'saved') return this.writing;
    const json = this.present;
    const copy = $state.snapshot(p) as Project;
    const at = this.projects.findIndex((x) => x.id === p.id);
    if (at >= 0) this.projects.splice(at, 1);
    this.projects.unshift(copy);
    this.writing = this.writing.then(async () => {
      if (!(await this.write(copy, json))) this.saving = 'failed';
      else if (this.present === json) this.saving = 'saved';
    });
    return this.writing;
  }

  private async write(copy: Project, json: string): Promise<boolean> {
    try {
      await store.save(copy, json);
      this.unsaved.delete(copy.id);
      return true;
    } catch (e) {
      this.unsaved.set(copy.id, { copy, json });
      this.toast(`"${copy.name}" could not be saved: ${message(e)}`, true);
      return false;
    }
  }

  /** Call before the app closes. Returns the names of projects whose changes still could not be saved. */
  async leave(): Promise<string[]> {
    await this.flush();
    for (const { copy, json } of [...this.unsaved.values()]) {
      // The open one was tried just now.
      if (copy.id !== this.project?.id || this.saving !== 'failed') await this.write(copy, json);
    }
    return [...this.unsaved.values()].map((u) => u.copy.name);
  }

  /** Deletes the audio of removed songs and stems. Only for when undo can't bring them back any more. */
  async tidy() {
    const p = this.project;
    if (!p) return;
    try {
      await store.tidy(p.id, p.sources.map((s) => s.file));
    } catch {
      /* it gets another chance the next time the project opens */
    }
  }

  // Projects

  private adopt(project: Project) {
    this.project = project;
    this.present = JSON.stringify(project);
    this.saving = 'saved';
    this.past = [];
    this.future = [];
    this.flags();
    this.chain = 0;
    this.selectedKey = undefined;
    this.selectedClips = [];
    // It may use a light show that only the last project has.
    this.copiedLight = undefined;
    engine.live.reset();
  }

  private async close() {
    await this.flush();
    this.past = [];
    this.future = [];
    this.flags();
    await this.tidy();
    engine.stopPreview();
    engine.live.reset();
    engine.tape.reset();
    engine.buffers.clear();
    this.stopSplit();
    this.stems.clear();
    this.analyses.clear();
    this.peaks.clear();
  }

  private async work<T>(label: string, fn: () => Promise<T>): Promise<T | undefined> {
    if (this.busy) return;
    this.busy = label;
    try {
      return await fn();
    } catch (e) {
      this.toast(message(e), true);
    } finally {
      this.busy = undefined;
    }
  }

  open(id: string, page: PageId = 'perform') {
    return this.work('Opening', async () => {
      const saved = this.projects.find((p) => p.id === id);
      if (!saved) return;
      if (this.project?.id !== id) {
        await this.close();
        const project = $state.snapshot(saved) as Project;
        this.adopt(project);
        for (const s of project.sources) {
          try {
            const buffer = await engine.decode(await store.readAudio(id, s.file));
            engine.buffers.set(s.id, s.gain ? amplify(buffer, s.gain) : buffer);
          } catch {
            this.toast(`"${s.name}" could not be loaded, so its clips will be silent.`, true);
          }
        }
        this.mendStems();
        await this.tidy();
        this.audioVersion++;
      }
      this.page = page;
    });
  }

  /** Gives stems that were once saved too quietly their volume back, by comparing them with their song. */
  private mendStems() {
    const p = this.project!;
    let some = false;
    for (const song of p.sources) {
      const whole = engine.buffers.get(song.id);
      // Reading them at another sample rate can round the length differently.
      const parts = p.sources.filter((s) => s !== song && whole && Math.abs((engine.buffers.get(s.id)?.length ?? 0) - whole.length) < 32);
      if (!whole || parts.length < 2) continue;
      const sounds = parts.map((s) => engine.buffers.get(s.id)!);
      volumesIn(whole, sounds).forEach((gain, i) => {
        // Turned down, its highest peak was put right at 1. Others were made that quiet on purpose.
        if (!gain || gain < 1.004 || parts[i].gain || peakOf(sounds[i]) < 0.99) return;
        parts[i].gain = gain;
        amplify(sounds[i], gain);
        some = true;
      });
    }
    if (!some) return;
    // Not a step for Undo.
    this.present = JSON.stringify(p);
    this.queueSave();
    this.toast('Some stems here were saved too quietly. They are as loud as in the song again.');
  }

  /** Starts a project around a song, already cut and laid out so it plays at once. */
  createFromSong(file: File) {
    return this.work('Reading the song', async () => {
      const bytes = await file.arrayBuffer();
      const buffer = await this.decodeFile(file.name, bytes.slice(0));
      await this.close();
      const project = blankProject(baseName(file.name).slice(0, 80) || 'Untitled');
      this.adopt(project);
      const source = await this.addSource(file.name, new Uint8Array(bytes), buffer);
      this.busy = 'Finding the beat';
      const analysis = await this.analysisOf(source.id);
      const p = this.project!;
      if (analysis) Object.assign(p, skipSilence(analysis, await detectTempo(analysis)));
      this.commit();
      await this.flush();
      this.past = [];
      this.flags();
      this.page = 'chop';
    });
  }

  createDemo() {
    return this.work('Making the demo song', async () => {
      const { makeDemo } = await import('./demo');
      await this.close();
      const { project, song, drums } = await makeDemo();
      for (const [source, buffer, wav] of [song, drums]) {
        await store.writeAudio(project.id, source.file, wav);
        engine.buffers.set(source.id, buffer);
      }
      this.adopt(project);
      this.audioVersion++;
      this.saving = 'saving';
      await this.flush();
      // They would play over the start of the song.
      this.muted = [drums[0].id];
      this.page = 'perform';
    });
  }

  importBundle(file: File) {
    return this.work('Importing', async () => {
      const project = await unpack(new Uint8Array(await file.arrayBuffer()));
      this.projects.unshift(project);
      this.toast(`Imported "${project.name}"`);
    });
  }

  exportBundle(id: string) {
    return this.work('Exporting', async () => {
      await this.flush();
      const p = this.projects.find((x) => x.id === id);
      if (!p) return;
      const bytes = await pack($state.snapshot(p) as Project);
      if (await store.exportFile(`${fileSafe(p.name)}.tapdeck`, 'Tapdeck project', bytes)) this.toast(`Exported "${p.name}"`);
    });
  }

  duplicate(id: string) {
    return this.work('Copying', async () => {
      await this.flush();
      const p = this.projects.find((x) => x.id === id);
      if (!p) return;
      const copy = await unpack(await pack($state.snapshot(p) as Project));
      copy.name = `${p.name} copy`.slice(0, 120);
      await store.save(copy, JSON.stringify(copy));
      this.projects.unshift(copy);
    });
  }

  rename(id: string, name: string) {
    const clean = name.trim().slice(0, 80);
    const p = this.projects.find((x) => x.id === id);
    if (!p || !clean || clean === p.name) return;
    if (this.project?.id === id) {
      this.project.name = clean;
      this.commit();
      p.name = clean;
    } else {
      p.name = clean;
      const copy = $state.snapshot(p) as Project;
      void this.write(copy, JSON.stringify(copy));
    }
  }

  remove(id: string) {
    return this.work('Deleting', async () => {
      if (this.project?.id === id) {
        // Drop the pending save first, or it would bring the project back.
        clearTimeout(this.timer);
        this.saving = 'saved';
        await this.close();
        this.project = undefined;
        this.present = '';
      }
      await store.remove(id);
      this.unsaved.delete(id);
      this.projects = this.projects.filter((p) => p.id !== id);
    });
  }

  // Audio

  private async decodeFile(name: string, bytes: ArrayBuffer) {
    try {
      return await engine.decode(bytes);
    } catch {
      throw new Error(`"${name}" could not be read. Try an MP3, WAV, FLAC, OGG or M4A file.`);
    }
  }

  private async addSource(name: string, bytes: Uint8Array<ArrayBuffer>, buffer: AudioBuffer, gain = 1): Promise<Source> {
    const ext = /\.([A-Za-z0-9]{1,5})$/.exec(name)?.[1].toLowerCase() ?? 'audio';
    const id = uid('s');
    const source: Source = { id, name: baseName(name).slice(0, 80) || 'Audio', file: `${id}.${ext}`, duration: buffer.duration, ...(gain > 1 ? { gain } : {}) };
    await store.writeAudio(this.project!.id, source.file, bytes);
    engine.buffers.set(id, buffer);
    this.project!.sources.push(source);
    this.audioVersion++;
    return source;
  }

  /** Adds more files. Short ones become one clip each, ready to map. */
  addFiles(files: File[]) {
    return this.work('Adding audio', async () => {
      const added: Source[] = [];
      for (const file of files) {
        const bytes = await file.arrayBuffer();
        const buffer = await this.decodeFile(file.name, bytes.slice(0));
        const source = await this.addSource(file.name, new Uint8Array(bytes), buffer);
        added.push(source);
        if (buffer.duration <= 20) {
          this.project!.clips.push({
            id: uid('c'), source: source.id, name: source.name, start: 0, end: buffer.duration, color: 12, fadeIn: 0, fadeOut: 0,
          });
        }
      }
      this.commit();
      return added.at(-1)?.id;
    });
  }

  renameSource(id: string, name: string) {
    const s = this.project!.sources.find((s) => s.id === id);
    name = name.trim().slice(0, 80);
    if (!s || !name || name === s.name) return;
    s.name = name;
    this.commit();
  }

  removeSource(id: string) {
    const p = this.project!;
    if (this.splitting?.source === id) this.stopSplit();
    this.stems.delete(id);
    this.dropClips(p.clips.filter((c) => c.source === id).map((c) => c.id));
    p.sources = p.sources.filter((s) => s.id !== id);
    this.commit();
  }

  /** Takes a song apart. It carries on while the user does other things. */
  async split(source: string, quick: boolean) {
    const buffer = engine.buffers.get(source);
    if (!buffer) return;
    this.stopSplit();
    const stopper = (this.stopper = new AbortController());
    this.splitting = { source, quick, done: 0 };
    try {
      const show = (p: Progress) => {
        if (this.stopper === stopper) this.splitting = { source, quick, ...p };
      };
      const roughly = () => splitQuick(buffer, stopper.signal, (done) => show({ done }));
      const parts = await (quick ? roughly() : splitWithModel(buffer, stopper.signal, show).catch((e) => {
        if (stopper.signal.aborted) throw e;
        console.warn(e);
        quick = true;
        this.toast('The full splitter could not run here, so this is the quick one.', true);
        return roughly();
      }));
      // Each song's parts take a lot of memory, so only the latest is kept.
      this.stems.clear();
      this.stems.set(source, { parts, quick });
      return this.stems.get(source);
    } catch (e) {
      if (!stopper.signal.aborted) this.toast(message(e), true);
    } finally {
      if (this.stopper === stopper) this.splitting = undefined;
    }
  }

  stopSplit() {
    this.stopper?.abort();
    this.stopper = undefined;
    this.splitting = undefined;
  }

  /** Adds finished stems to the project, lined up with the song they came from. */
  addStems(from: string, made: { name: string; make: () => AudioBuffer }[], copyCuts: boolean) {
    return this.work(made.length > 1 ? 'Making the stems' : 'Making the stem', async () => {
      const p = this.project!;
      const cuts = copyCuts ? p.clips.filter((c) => c.source === from).map((c) => ({ ...c })) : [];
      let last: string | undefined;
      for (const { name, make } of made) {
        await breathe();
        const buffer = make();
        const gain = Math.max(1, peakOf(buffer));
        const source = await this.addSource(`${name}.wav`, encodeWav(buffer, 1 / gain), buffer, gain);
        last = source.id;
        if (cuts.length) await this.analysisOf(last);
        for (const c of cuts) {
          p.clips.push({ ...c, id: uid('c'), source: last, color: colorOf(this.analyses.get(last), c.start, c.end, p.clips.at(-1)?.color) });
        }
      }
      this.sortClips();
      this.commit();
      return last;
    });
  }

  async analysisOf(source: string): Promise<Analysis | undefined> {
    const buffer = engine.buffers.get(source);
    if (!buffer) return;
    let a = this.analyses.get(source);
    if (!a) this.analyses.set(source, (a = await analyse(buffer)));
    return a;
  }

  async peaksOf(source: string): Promise<Peaks | undefined> {
    const buffer = engine.buffers.get(source);
    if (!buffer) return;
    let p = this.peaks.get(source);
    if (!p) this.peaks.set(source, (p = await makePeaks(buffer)));
    return p;
  }

  // Clips

  private dropClips(ids: string[]) {
    const p = this.project!;
    const gone = new Set(ids);
    p.clips = p.clips.filter((c) => !gone.has(c.id));
    for (const pads of p.chains) {
      for (const code in pads) {
        const pad = pads[code];
        if (!pad.clips.some((id) => gone.has(id))) continue;
        pad.clips = pad.clips.filter((id) => !gone.has(id));
        if (!pad.clips.length && pad.go === undefined) delete pads[code];
      }
    }
    this.selectedClips = this.selectedClips.filter((id) => !gone.has(id));
  }

  deleteClips(ids: string[]) {
    if (!ids.length) return;
    this.dropClips(ids);
    this.commit();
  }

  private newClip(source: string, start: number, end: number): Clip {
    const p = this.project!;
    const before = p.clips.filter((c) => c.source === source && c.start < start).at(-1);
    const clip: Clip = {
      id: uid('c'), source, start, end, name: placeName(p, start),
      color: colorOf(this.analyses.get(source), start, end, before?.color), fadeIn: 0, fadeOut: 0,
    };
    p.clips.push(clip);
    this.sortClips();
    return p.clips.find((c) => c.id === clip.id)!;
  }

  addClip(source: string, start: number, end: number): Clip {
    const clip = this.newClip(source, start, end);
    this.selectedClips = [clip.id];
    this.commit();
    return clip;
  }

  /**
   * Cuts the song at a time. Clips are what lies between two cuts, so the first
   * cut only leaves a mark: this returns it, to pass back in with the next one.
   */
  cutAt(source: string, t: number, mark?: number): number | undefined {
    const p = this.project!;
    const NEAR = 0.012;
    const clips = p.clips.filter((c) => c.source === source);
    if (clips.some((c) => Math.abs(c.start - t) < NEAR || Math.abs(c.end - t) < NEAR)) return mark;
    if (mark !== undefined && Math.abs(mark - t) < NEAR) return mark;
    this.selectedClips = [];

    const inside = clips.filter((c) => t > c.start && t < c.end).sort((a, b) => a.end - a.start - (b.end - b.start))[0];
    if (inside) {
      const { end } = inside;
      inside.end = t;
      // Each half keeps the fade at its own outer end.
      this.newClip(source, t, end).fadeOut = inside.fadeOut;
      inside.fadeOut = 0;
      this.commit();
      return mark;
    }
    // Between clips: reach back to the cut before, or on to the one after.
    const left = Math.max(-Infinity, ...clips.map((c) => c.end).filter((v) => v < t), mark !== undefined && mark < t ? mark : -Infinity);
    const right = Math.min(Infinity, ...clips.map((c) => c.start).filter((v) => v > t), mark !== undefined && mark > t ? mark : Infinity);
    if (left > -Infinity) this.newClip(source, left, t);
    else if (right < Infinity) this.newClip(source, t, right);
    else return t;
    this.commit();
    return mark === left || mark === right ? undefined : mark;
  }

  /** Takes a cut away. The clips on both sides become one. */
  uncut(source: string, t: number) {
    const p = this.project!;
    const near = (v: number) => Math.abs(v - t) < 0.002;
    const before = p.clips.find((c) => c.source === source && near(c.end));
    const after = p.clips.find((c) => c.source === source && near(c.start));
    if (before && after) {
      before.end = after.end;
      before.fadeOut = after.fadeOut;
      this.dropClips([after.id]);
    } else if (before ?? after) {
      this.dropClips([(before ?? after)!.id]);
    }
    this.commit();
  }

  /** Joins clips that touch into one. */
  joinClips(ids: string[]) {
    const p = this.project!;
    const all = p.clips.filter((c) => ids.includes(c.id)).sort((a, b) => a.start - b.start);
    const gone: string[] = [];
    let keep = all[0];
    for (const c of all.slice(1)) {
      if (c.source === keep.source && c.start <= keep.end + 0.002) {
        if (c.end >= keep.end) keep.fadeOut = c.fadeOut;
        keep.end = Math.max(keep.end, c.end);
        gone.push(c.id);
      } else {
        keep = c;
      }
    }
    if (!gone.length) return;
    this.dropClips(gone);
    this.commit();
  }

  /** Sets a fade on several clips. The fade at the other end gives way. Commit when done. */
  setFade(ids: string[], side: 'fadeIn' | 'fadeOut', seconds: number) {
    if (!Number.isFinite(seconds)) return;
    const other = side === 'fadeIn' ? 'fadeOut' : 'fadeIn';
    for (const c of this.project!.clips) {
      if (!ids.includes(c.id)) continue;
      const length = c.end - c.start;
      c[side] = Math.min(length, Math.max(0, seconds));
      c[other] = Math.min(c[other], length - c[side]);
    }
  }

  /** Changes the timing. Clips still named after their place get their new name. */
  retime(change: (t: Timing) => void) {
    const p = this.project!;
    const before: Timing = { bpm: p.bpm, offset: p.offset, changes: p.changes.map((c) => ({ ...c })) };
    const named = p.clips.filter((c) => c.name === placeName(before, c.start));
    change(p);
    p.changes = p.changes.filter((c) => c.at > p.offset + 0.01).sort((a, b) => a.at - b.at);
    for (const c of named) c.name = placeName(p, c.start);
    this.commit();
  }

  /** After an edge moved: clips still named after their place follow it. */
  moved(id: string, from: number) {
    const clip = this.clipById.get(id);
    if (clip && clip.name === placeName(this.project!, from)) clip.name = placeName(this.project!, clip.start);
  }

  private sortClips() {
    const order = new Map(this.project!.sources.map((s, i) => [s.id, i]));
    this.project!.clips.sort((a, b) => order.get(a.source)! - order.get(b.source)! || a.start - b.start);
  }

  // Keys

  pad(code: string, chain = this.chain): Pad | undefined {
    return this.project?.chains[chain]?.[code];
  }

  assign(code: string, clipIds: string[], add = false) {
    const p = this.project!;
    const clips = clipIds.map((id) => this.clipById.get(id)).filter((c): c is Clip => !!c);
    if (!clips.length) return;
    const pads = p.chains[this.chain];
    const old = pads[code];
    if (old) {
      if (add) {
        old.clips.push(...clips.map((c) => c.id));
      } else {
        old.clips = clips.map((c) => c.id);
        old.light.color = clips[0].color;
      }
    } else {
      pads[code] = { ...newPad(clips[0], this.lastLight), clips: clips.map((c) => c.id) };
    }
    this.selectedKey = code;
    this.commit();
  }

  /** New pads borrow the effect used last, so a look carries across the board. */
  lastLight: { effect: string; speed: number } | undefined;
  /** Copied on the Lights page, to paste onto other keys and chains. */
  copiedLight = $state<Light>();

  /** Makes a key lead to another chain, with or without a sound of its own. */
  setGo(code: string, go: number | 'new' | undefined) {
    if (go === 'new') {
      if (!this.canAddChain) return;
      go = this.project!.chains.push({}) - 1;
    }
    const pads = this.project!.chains[this.chain];
    if (go !== undefined && !pads[code]) {
      pads[code] = { clips: [], mode: 'once', cut: 0, gain: 1, light: { effect: 'glow', color: 12, color2: 12, speed: 2 } };
    }
    const pad = pads[code];
    if (!pad) return;
    if (go === undefined) delete pad.go;
    else pad.go = go;
    if (!pad.clips.length && pad.go === undefined) delete pads[code];
    this.commit();
  }

  clearPad(code: string) {
    delete this.project!.chains[this.chain][code];
    this.commit();
  }

  /** Swaps two keys, or moves a pad to an empty one. */
  movePad(from: string, to: string) {
    if (from === to) return;
    const pads = this.project!.chains[this.chain];
    const a = pads[from];
    const b = pads[to];
    if (!a) return;
    pads[to] = a;
    if (b) pads[from] = b;
    else delete pads[from];
    this.selectedKey = to;
    this.commit();
  }

  /** Lays unmapped clips on free keys, chain after chain. */
  fill(ids: string[]) {
    const p = this.project!;
    const order = fillOrder(p.numberRow);
    const queue = ids.map((id) => this.clipById.get(id)).filter((c): c is Clip => !!c);
    const total = queue.length;
    let chain = this.chain;
    const effects = ['ripple', 'cross', 'burst', 'diagonals', 'swirl', 'row', 'sparkle', 'column'];
    for (; chain < p.chains.length && queue.length; chain++) {
      for (const code of order) {
        if (!queue.length) break;
        if (p.chains[chain][code]) continue;
        p.chains[chain][code] = newPad(queue.shift()!, this.lastLight ?? { effect: effects[chain % effects.length] });
      }
    }
    this.commit();
    const placed = total - queue.length;
    this.toast(queue.length ? `Placed ${plural(placed, 'clip')}. ${queue.length} did not fit.` : `Placed ${plural(placed, 'clip')}`, queue.length > 0);
  }

  get canAddChain() {
    return (this.project?.chains.length ?? MAX_CHAINS) < MAX_CHAINS;
  }

  /** Adds an empty chain at the end and shows it. */
  addChain() {
    if (!this.canAddChain) return;
    this.chain = this.project!.chains.push({}) - 1;
    this.commit();
  }

  /** Only the last one goes, so no other chain changes its number. The first eight always stay. */
  get canRemoveChain() {
    const n = this.project?.chains.length ?? 0;
    return n > CHAINS && this.chain === n - 1;
  }

  removeChain() {
    if (!this.canRemoveChain) return;
    const { chains } = this.project!;
    const gone = this.chain;
    this.chain = gone - 1;
    chains.pop();
    // Keys that led there stay where they are now.
    for (const pads of chains) {
      for (const code in pads) {
        if (pads[code].go !== gone) continue;
        delete pads[code].go;
        if (!pads[code].clips.length) delete pads[code];
      }
    }
    this.commit();
  }

  clearChain() {
    this.project!.chains[this.chain] = {};
    this.commit();
  }
}

export const fileSafe = (name: string) => name.replace(/[^\p{L}\p{N} ._-]/gu, '').trim() || 'Tapdeck';

export const app = new App();
