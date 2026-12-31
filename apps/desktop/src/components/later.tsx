import { type ComponentType, type ReactNode, useEffect, useState } from "react";
import { motionOn } from "../lib/motion";
import { inTurn } from "../lib/turns";
import { Spinner } from "./ui";

const WAITING = (
  <div className="boot-screen">
    <Spinner />
  </div>
);

/**
 * A page whose code is fetched when it is first needed, or before, with `load`. React's own `lazy`
 * keeps the spinner on screen for 300 ms however fast the code arrives.
 */
export function later<P extends object>(fetchCode: () => Promise<ComponentType<P>>) {
  let Page: ComponentType<P> | undefined;
  let fetching: Promise<void> | undefined;
  const load = () => {
    fetching ??= fetchCode().then(
      (c) => {
        Page = c;
      },
      (err) => {
        fetching = undefined; // The next one who needs it tries again.
        throw err;
      },
    );
    return fetching;
  };
  function Later({ waiting = WAITING, ...props }: P & { waiting?: ReactNode }) {
    const [state, setState] = useState<{ ready: boolean; error?: unknown }>({ ready: !!Page });
    const { ready, error } = state;
    useEffect(() => {
      if (ready) return;
      let gone = false;
      load().then(
        () => !gone && setState({ ready: true }),
        (error) => !gone && setState({ ready: false, error }),
      );
      return () => {
        gone = true;
      };
    }, [ready]);
    if (error) throw error;
    return ready && Page ? <Page {...(props as unknown as P)} /> : waiting;
  }
  return Object.assign(Later, { load });
}

/**
 * Its content comes a frame or two after what is around it, so that no frame has to build both.
 * With `now` it is there at once.
 */
export function InTurn({
  now = false,
  waiting = null,
  children,
}: {
  now?: boolean;
  waiting?: ReactNode;
  children: ReactNode;
}) {
  const [here, setHere] = useState(() => now || !motionOn());
  useEffect(() => (here ? undefined : inTurn(() => setHere(true))), [here]);
  return here ? children : waiting;
}
