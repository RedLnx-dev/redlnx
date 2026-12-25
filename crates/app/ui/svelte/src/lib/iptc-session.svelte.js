// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

// The photos open in the IPTC workspace: what each one's sidecar holds, what
// is typed and not written yet, and the change being prepared for all of them.

import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import { libraryAssetDetails } from './library-bridge.js';
import {
  IPTC_FIELDS,
  expandFields,
  expandText,
  hasVariables,
  loadIptcFields,
  rememberIptcValues,
  writeIptcChanges,
} from './iptc.svelte.js';

const EMPTY = Object.freeze({ fields: null, draft: Object.freeze({}), state: '', error: '' });

export class IptcSession {
  photos = $state.raw([]);
  index = $state(0);
  // 'one' writes the photo on screen as it is left; 'all' prepares a change
  // that only its own button writes.
  scope = $state('one');
  shared = $state.raw({});
  // The fields whose change also takes the place of a value a photo has.
  replacing = new SvelteSet();
  progress = $state(null);
  // The last write to several photos: what each held before it.
  undoable = $state.raw(null);
  #entries = new SvelteMap();
  #cameras = new SvelteMap();
  #live = true;
  #writing = new Map();

  constructor(photos) {
    this.photos = photos;
    void this.#read(photos.map((photo) => photo.path));
  }

  // The photo on screen and the next ones answer first, the rest as it comes.
  async #read(paths) {
    const isCurrent = () => this.#live;
    const onread = (read) => {
      for (const { path, fields, error } of read) {
        this.#entries.set(path, fields
          ? { ...this.entry(path), fields }
          : { ...this.entry(path), state: 'unreadable', error });
      }
    };
    await loadIptcFields(paths, { onread, isCurrent });
  }

  dispose() {
    this.#live = false;
  }

  entry(path) {
    return this.#entries.get(path) ?? EMPTY;
  }

  current = $derived(this.photos[this.index] ?? null);
  readCount = $derived(this.photos.filter(({ path }) => {
    const { fields, state } = this.entry(path);
    return fields || state === 'unreadable';
  }).length);
  reading = $derived(this.readCount < this.photos.length);
  failures = $derived(this.photos.filter(({ path }) => this.entry(path).error));

  /// 'reading', 'unreadable', 'saving', 'failed', 'unsaved', 'saved' (written
  /// here) or '' (as it was found).
  stateOf(path) {
    const { fields, draft, state } = this.entry(path);
    if (state) return state === 'saved' && Object.keys(draft).length ? 'unsaved' : state;
    if (Object.keys(draft).length) return 'unsaved';
    return fields ? '' : 'reading';
  }

  held(path, key) {
    const { fields, draft } = this.entry(path);
    return draft[key] ?? fields?.[key] ?? '';
  }

  context(photo, index = this.photos.indexOf(photo)) {
    const { fields, draft } = this.entry(photo.path);
    return {
      path: photo.path,
      index,
      captureTs: photo.capture_ts,
      camera: photo.model ?? this.#cameras.get(photo.path),
      fields: { ...fields, ...draft },
    };
  }

  // ── One photo ───────────────────────────────────────────────────────────

  edit(path, key, value) {
    const entry = this.entry(path);
    const draft = { ...entry.draft };
    if (entry.state !== 'saving' && value === (entry.fields?.[key] ?? '')) delete draft[key];
    else draft[key] = value;
    const reset = entry.state === 'failed' && !Object.keys(draft).length;
    this.#entries.set(path, reset ? { ...entry, draft, state: '', error: '' } : { ...entry, draft });
  }

  /// Writes what is typed for one photo. The next photo does not wait for it.
  commit(path) {
    const running = this.#writing.get(path);
    const next = (running ?? Promise.resolve()).then(() => this.#write(path));
    const settled = next.finally(() => this.#writing.get(path) === settled && this.#writing.delete(path));
    this.#writing.set(path, settled);
    return settled;
  }

  async #write(path) {
    const { draft } = this.entry(path);
    if (!Object.keys(draft).length) return;
    const photo = this.photos.find((candidate) => candidate.path === path);
    this.#entries.set(path, { ...this.entry(path), state: 'saving', error: '' });
    await this.needCameras(draft, [photo]);
    const change = trimmed(expandFields(draft, this.context(photo)));
    const failed = await writeIptcChanges([{ path, change }]);
    const after = this.entry(path);
    if (failed.has(path)) {
      this.#entries.set(path, { ...after, state: 'failed', error: failed.get(path) });
      return;
    }
    // What was typed while it was being written stays to be written.
    const left = Object.fromEntries(Object.entries(after.draft).filter(([key, value]) => value !== draft[key]));
    this.#entries.set(path, { fields: merged(after.fields, change), draft: left, state: 'saved', error: '' });
    this.undoable = null;
    rememberIptcValues(trimmed(draft));
  }

  go(index) {
    if (index < 0 || index >= this.photos.length || index === this.index) return;
    if (this.current && this.stateOf(this.current.path) === 'unsaved') void this.commit(this.current.path);
    this.index = index;
  }

  /// Every photo typed in, written; resolves when no write is running.
  async settle() {
    do {
      for (const { path } of this.photos) {
        if (this.stateOf(path) === 'unsaved') void this.commit(path);
      }
      await Promise.all(this.#writing.values());
      // Typed while the same photo was being written.
    } while (this.photos.some(({ path }) => this.stateOf(path) === 'unsaved'));
  }

  /// Something typed here is in no sidecar yet.
  hasUnwritten() {
    return Object.keys(this.shared).length > 0
      || this.photos.some(({ path }) => Object.keys(this.entry(path).draft).length > 0);
  }

  discard(path) {
    const entry = this.entry(path);
    this.#entries.set(path, { ...entry, draft: {}, state: '', error: '' });
  }

  // ── All of them ─────────────────────────────────────────────────────────

  /// The values the photos hold in a field, the most common first, and how
  /// many hold none.
  valuesOf(key) {
    const counts = new Map();
    let empty = 0;
    for (const { path } of this.photos) {
      if (!this.entry(path).fields) continue;
      const value = this.held(path, key);
      if (value) counts.set(value, (counts.get(value) ?? 0) + 1);
      else empty += 1;
    }
    const values = [...counts].map(([value, count]) => ({ value, count })).sort((left, right) => right.count - left.count);
    return { values, empty };
  }

  prepare(key, value) {
    this.shared = { ...this.shared, [key]: value };
  }

  drop(key) {
    const { [key]: _, ...rest } = this.shared;
    this.shared = rest;
    this.replacing.delete(key);
  }

  dropAll() {
    this.shared = {};
    this.replacing.clear();
  }

  // The part of the prepared change one photo takes: a field it already holds
  // another value in keeps it, unless that field replaces.
  #changeFor(photo, index, missing = null) {
    const { fields } = this.entry(photo.path);
    if (!fields) return { change: {}, kept: [] };
    const change = {};
    const kept = [];
    const context = this.context(photo, index);
    for (const [key, value] of Object.entries(this.shared)) {
      if (!fields[key] || this.replacing.has(key)) context.fields[key] = value;
    }
    for (const [key, text] of Object.entries(this.shared)) {
      const value = (hasVariables(text) ? expandText(text, context, missing) : text).trim();
      const held = fields[key] ?? '';
      if (held === value) continue;
      if (held && !this.replacing.has(key)) kept.push(key);
      else change[key] = value;
    }
    return { change, kept };
  }

  /// What the button would write now.
  pending = $derived.by(() => {
    const keys = Object.keys(this.shared);
    const perField = Object.fromEntries(keys.map((key) => [key, { changed: 0, kept: 0 }]));
    const changes = [];
    if (keys.length) {
      this.photos.forEach((photo, index) => {
        const { change, kept } = this.#changeFor(photo, index);
        for (const key of kept) perField[key].kept += 1;
        for (const key of Object.keys(change)) perField[key].changed += 1;
        if (Object.keys(change).length) changes.push({ path: photo.path, change });
      });
    }
    return { keys, perField, changes };
  });

  async #writeAll(changes) {
    this.progress = { done: 0, total: changes.length };
    const failed = await writeIptcChanges(changes, (done) => (this.progress = { done, total: changes.length }));
    for (const { path, change } of changes) {
      const entry = this.entry(path);
      this.#entries.set(path, failed.has(path)
        ? { ...entry, draft: change, state: 'failed', error: failed.get(path) }
        : { ...entry, fields: merged(entry.fields, change), state: 'saved', error: '' });
    }
    this.progress = null;
    return failed;
  }

  /// Writes the prepared change. Resolves to `{ written, failed }`.
  async writePending() {
    await this.needCameras(this.shared, this.photos);
    const { changes } = this.pending;
    const before = changes.map(({ path, change }) => ({
      path,
      change: Object.fromEntries(Object.keys(change).map((key) => [key, this.entry(path).fields?.[key] ?? ''])),
    }));
    rememberIptcValues(trimmed(this.shared));
    const failed = await this.#writeAll(changes);
    this.undoable = before.filter(({ path }) => !failed.has(path));
    this.dropAll();
    return { written: changes.length - failed.size, failed };
  }

  async undo() {
    const before = this.undoable;
    this.undoable = null;
    if (!before?.length) return null;
    const failed = await this.#writeAll(before);
    return { written: before.length - failed.size, failed };
  }

  // ── Previews of the variables ───────────────────────────────────────────

  preview(key) {
    if (this.scope === 'one') return expandText(this.held(this.current.path, key), this.context(this.current));
    return this.#changeFor(this.current, this.index).change[key] ?? this.held(this.current.path, key);
  }

  // The camera is read for the photos it is asked for, and only when a text
  // names it.
  async needCameras(fields, photos) {
    if (!Object.values(fields).some((value) => /\{camera\}/.test(value))) return;
    const wanted = photos.filter((photo) => !photo.model && !this.#cameras.has(photo.path));
    for (let at = 0; this.#live && at < wanted.length; at += 8) {
      await Promise.all(wanted.slice(at, at + 8).map(async (photo) => {
        const details = await libraryAssetDetails(photo.asset_id).catch(() => null);
        this.#cameras.set(photo.path, details?.model ?? '');
      }));
    }
  }
}

const trimmed = (fields) => Object.fromEntries(Object.entries(fields).map(([key, value]) => [key, String(value ?? '').trim()]));

function merged(fields, change) {
  const next = { ...fields, ...change };
  for (const key of IPTC_FIELDS) if (!next[key]) delete next[key];
  return next;
}
