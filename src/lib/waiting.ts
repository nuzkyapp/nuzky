/** Runs calls one after the other, each once the one before ended, however it ended. */
export function queue() {
  let last: Promise<unknown> = Promise.resolve();
  return <T>(call: () => Promise<T>) => {
    const next = last.then(call, call);
    last = next.catch(() => {});
    return next;
  };
}

/** Resolves whether `ok` came true within `ms`, asking at every change of `store`. */
export function until(store: { subscribe: (listener: () => void) => () => void }, ok: () => boolean, ms: number) {
  return new Promise<boolean>((resolve) => {
    if (ok()) return resolve(true);
    const done = (result: boolean) => {
      stop();
      clearTimeout(timeout);
      resolve(result);
    };
    const stop = store.subscribe(() => ok() && done(true));
    const timeout = setTimeout(() => done(ok()), ms);
  });
}
