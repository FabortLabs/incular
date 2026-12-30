// Writes one file in the site's private folder, for browsers that write there
// only from a worker (Safari before version 26). Answers each message with null
// or an error.
let folder, handle, file, position = 0;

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
  try {
    await handle.move(name);
  } catch {
    // No `move`, or not onto an earlier file.
    const target = await (await folder.getFileHandle(name, { create: true })).createSyncAccessHandle();
    position = 0;
    await target.truncate(0);
    const reader = (await handle.getFile()).stream().getReader();
    for (let next; !(next = await reader.read()).done; ) write(target, next.value);
    await target.flush();
    await target.close();
    await folder.removeEntry(handle.name);
  }
};

onmessage = async ({ data }) => {
  try {
    if (data.folders) {
      folder = await navigator.storage.getDirectory();
      for (const name of data.folders) folder = await folder.getDirectoryHandle(name, { create: true });
      handle = await folder.getFileHandle(data.unfinished, { create: true });
      file = await handle.createSyncAccessHandle();
    } else if (data.part) {
      write(file, data.part);
    } else if (data.name) {
      await finish(data.name);
    } else {
      await file.close();
      await folder.removeEntry(handle.name);
    }
    postMessage(null);
  } catch (error) {
    postMessage({ name: error.name, message: error.message });
  }
};
