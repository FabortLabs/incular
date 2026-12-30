// Writes one file in the site's private folder, for browsers that write there
// only from a worker (Safari before version 26). Answers each message with null
// or an error.
let folder, unfinished, handle, file, position = 0;

const write = (target, part) => {
  while (part.length) {
    const written = target.write(part, { at: position });
    position += written;
    part = part.subarray(written);
  }
};

const finish = async (name) => {
  await file.flush();
  await file.close();
  file = null;
  try {
    await handle.move(folder, name);
  } catch (error) {
    // Safari 16 does not move onto an earlier file, so that one steps aside.
    const earlier = await folder.getFileHandle(name).catch(() => null);
    if (!earlier) throw error;
    const aside = `${unfinished}-old`;
    await earlier.move(folder, aside);
    try {
      await handle.move(folder, name);
    } catch (error) {
      await earlier.move(folder, name);
      throw error;
    }
    await folder.removeEntry(aside).catch(() => {});
  }
};

const discard = async () => {
  await file?.close();
  file = null;
  await folder?.removeEntry(unfinished);
};

// Removes what a page left when it was closed. Another one may still write a
// recent file.
const sweep = async () => {
  const day = 24 * 60 * 60 * 1000;
  const old = [];
  for await (const entry of folder.values()) {
    if (!entry.name.startsWith(".incular-") || entry.kind !== "file") continue;
    if (Date.now() - (await entry.getFile()).lastModified > day) old.push(entry.name);
  }
  for (const name of old) await folder.removeEntry(name);
};

onmessage = async ({ data }) => {
  try {
    if (data.folders) {
      unfinished = data.unfinished;
      folder = await navigator.storage.getDirectory();
      for (const name of data.folders) folder = await folder.getDirectoryHandle(name, { create: true });
      if (data.sweep) await sweep().catch(() => {});
      handle = await folder.getFileHandle(unfinished, { create: true });
      file = await handle.createSyncAccessHandle();
    } else if (data.part) {
      write(file, data.part);
    } else if (data.name) {
      await finish(data.name);
    } else {
      await discard();
    }
    postMessage(null);
  } catch (error) {
    await discard().catch(() => {});
    postMessage({ name: error.name, message: error.message });
  }
};
