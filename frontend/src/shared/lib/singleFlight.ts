/** Reject a second click synchronously until the in-flight task settles. */
export function singleFlight() {
  let pending = false;
  return async function run<T>(action: () => Promise<T>): Promise<T | undefined> {
    if (pending) return undefined;
    pending = true;
    try {
      return await action();
    } finally {
      pending = false;
    }
  };
}
