import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Project } from './types';

type Bytes = Uint8Array<ArrayBuffer>;

/** Where projects live. The desktop app uses files; a plain browser uses IndexedDB. */
export interface Store {
  /** Every project. One that is damaged comes back as text. */
  list(): Promise<unknown[]>;
  save(project: Project, json: string): Promise<void>;
  remove(id: string): Promise<void>;
  writeAudio(id: string, file: string, bytes: Bytes): Promise<void>;
  readAudio(id: string, file: string): Promise<ArrayBuffer>;
  /** Deletes audio that is neither in `keep` nor in the project as it was last saved. */
  tidy(id: string, keep: string[]): Promise<void>;
  /** Lets the user pick a place to save. Returns false if they cancel. */
  exportFile(name: string, label: string, bytes: Bytes): Promise<boolean>;
  location(): Promise<string>;
}

const disk: Store = {
  list: () => invoke('projects_list'),
  save: (project, json) => invoke('project_save', { id: project.id, json }),
  remove: (id) => invoke('project_delete', { id }),
  writeAudio: (id, file, bytes) =>
    invoke('audio_write', bytes, { headers: { 'x-project': encodeURIComponent(id), 'x-file': encodeURIComponent(file) } }),
  async readAudio(id, file) {
    const data = await invoke<ArrayBuffer | number[]>('audio_read', { id, file });
    return data instanceof ArrayBuffer ? data : new Uint8Array(data).buffer;
  },
  tidy: (id, keep) => invoke('audio_tidy', { id, keep }),
  exportFile: (name, label, bytes) =>
    invoke('file_export', bytes, { headers: { 'x-name': encodeURIComponent(name), 'x-label': encodeURIComponent(label) } }),
  location: () => invoke('projects_path'),
};

async function download(name: string, _label: string, bytes: Bytes): Promise<boolean> {
  const url = URL.createObjectURL(new Blob([bytes]));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
  return true;
}

function parse(json: string): unknown {
  try {
    return JSON.parse(json);
  } catch {
    return json;
  }
}

function browserStore(): Store {
  const open = new Promise<IDBDatabase>((ok, fail) => {
    const req = indexedDB.open('tapdeck', 1);
    req.onupgradeneeded = () => {
      req.result.createObjectStore('projects');
      req.result.createObjectStore('audio');
    };
    req.onsuccess = () => ok(req.result);
    req.onerror = () => fail(req.error);
  });
  const run = async <T>(store: string, write: boolean, fn: (s: IDBObjectStore) => IDBRequest<T>) => {
    const db = await open;
    return new Promise<T>((ok, fail) => {
      const req = fn(db.transaction(store, write ? 'readwrite' : 'readonly').objectStore(store));
      req.onsuccess = () => ok(req.result);
      req.onerror = () => fail(req.error);
    });
  };
  return {
    list: async () => (await run<string[]>('projects', false, (s) => s.getAll())).map(parse),
    save: async (p, json) => void (await run('projects', true, (s) => s.put(json, p.id))),
    async remove(id) {
      await run('projects', true, (s) => s.delete(id));
      await run('audio', true, (s) => s.delete(IDBKeyRange.bound(`${id}/`, `${id}/\uffff`)));
    },
    writeAudio: async (id, file, bytes) => void (await run('audio', true, (s) => s.put(bytes, `${id}/${file}`))),
    async readAudio(id, file) {
      const bytes = await run<Bytes | undefined>('audio', false, (s) => s.get(`${id}/${file}`));
      if (!bytes) throw new Error(`${file} is missing from this project`);
      return bytes.slice().buffer;
    },
    async tidy(id, keep) {
      const saved = await run<string | undefined>('projects', false, (s) => s.get(id));
      if (!saved) return;
      const keys = await run('audio', false, (s) => s.getAllKeys(IDBKeyRange.bound(`${id}/`, `${id}/\uffff`)));
      for (const key of keys as string[]) {
        const file = key.slice(id.length + 1);
        if (!keep.includes(file) && !saved.includes(file)) await run('audio', true, (s) => s.delete(key));
      }
    },
    exportFile: download,
    location: async () => 'this browser',
  };
}

/** Used when a browser blocks storage: everything works, nothing is kept. */
function memoryStore(): Store {
  const audio = new Map<string, Bytes>();
  const projects = new Map<string, string>();
  return {
    list: async () => [...projects.values()].map((j) => JSON.parse(j)),
    save: async (p, json) => void projects.set(p.id, json),
    remove: async (id) => void projects.delete(id),
    writeAudio: async (id, file, bytes) => void audio.set(`${id}/${file}`, bytes),
    async readAudio(id, file) {
      const bytes = audio.get(`${id}/${file}`);
      if (!bytes) throw new Error(`${file} is missing from this project`);
      return bytes.slice().buffer;
    },
    tidy: async () => {},
    exportFile: download,
    location: async () => 'memory, until you close the page',
  };
}

export const desktop = isTauri();
/** The one-page browser preview can't save files, so it hides those buttons. */
export const canExport = import.meta.env.MODE !== 'preview-page';

async function pick(): Promise<Store> {
  if (desktop) return disk;
  try {
    const s = browserStore();
    await s.list();
    return s;
  } catch {
    return memoryStore();
  }
}

const chosen = pick();

/** Forwards to whichever store was picked. */
export const store: Store = {
  list: async () => (await chosen).list(),
  save: async (p, j) => (await chosen).save(p, j),
  remove: async (id) => (await chosen).remove(id),
  writeAudio: async (id, f, b) => (await chosen).writeAudio(id, f, b),
  readAudio: async (id, f) => (await chosen).readAudio(id, f),
  tidy: async (id, k) => (await chosen).tidy(id, k),
  exportFile: async (n, l, b) => (await chosen).exportFile(n, l, b),
  location: async () => (await chosen).location(),
};
