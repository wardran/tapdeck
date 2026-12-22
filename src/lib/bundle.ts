import { strFromU8, strToU8, unzipSync, zipSync } from 'fflate';
import type { Project } from './types';
import { readProject } from './project';
import { store } from './storage';
import { uid } from './util';

/** A .tapdeck file is a zip holding project.json and the audio it uses. */
export async function pack(project: Project): Promise<Uint8Array<ArrayBuffer>> {
  const files: Record<string, Uint8Array> = { 'project.json': strToU8(JSON.stringify(project)) };
  for (const s of project.sources) files[`audio/${s.file}`] = new Uint8Array(await store.readAudio(project.id, s.file));
  // Audio is already dense, so storing it is much faster than compressing it.
  return zipSync(files, { level: 0 }) as Uint8Array<ArrayBuffer>;
}

/** Stores the contents under a new id, so it never overwrites a project. */
export async function unpack(bytes: Uint8Array): Promise<Project> {
  let files: Record<string, Uint8Array>;
  try {
    files = unzipSync(bytes, { filter: (f) => f.name === 'project.json' || f.name.startsWith('audio/') });
  } catch {
    throw new Error('That file could not be opened. It may be damaged.');
  }
  if (!files['project.json']) throw new Error('That file is not a Tapdeck project.');
  const project = readProject(JSON.parse(strFromU8(files['project.json'])));
  project.id = uid('p');
  project.updatedAt = Date.now();
  for (const s of project.sources) {
    const audio = files[`audio/${s.file}`];
    if (!audio) throw new Error(`The project is missing its audio file "${s.name}".`);
    await store.writeAudio(project.id, s.file, audio.slice());
  }
  await store.save(project, JSON.stringify(project));
  return project;
}
