import { useEffect, useRef } from "react";

/** True once the component is gone, so long polling loops know to stop. */
export function useUnmountedRef() {
  const unmountedRef = useRef(false);
  useEffect(() => {
    unmountedRef.current = false;
    return () => {
      unmountedRef.current = true;
    };
  }, []);
  return unmountedRef;
}
