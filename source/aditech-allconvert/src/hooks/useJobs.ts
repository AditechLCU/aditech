import { useEffect, useRef, useState } from "react";
import { api } from "../services/api";
import type { JobInfo } from "../types";

/** Live job list: initial snapshot + push updates from the engine. */
export function useJobs(onFinished?: (j: JobInfo) => void) {
  const [jobs, setJobs] = useState<Record<string, JobInfo>>({});
  const finishedCb = useRef(onFinished);
  finishedCb.current = onFinished;
  const notified = useRef(new Set<string>());

  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    api.listJobs().then((list) => {
      if (alive) setJobs((prev) => ({ ...Object.fromEntries(list.map((j) => [j.id, j])), ...prev }));
    });
    api.onJob((j) => {
      setJobs((prev) => {
        const before = prev[j.id];
        const done = ["completed", "failed", "cancelled"].includes(j.status);
        if (done && before?.status !== j.status && !notified.current.has(j.id)) {
          notified.current.add(j.id);
          queueMicrotask(() => finishedCb.current?.(j));
        }
        return { ...prev, [j.id]: j };
      });
    }).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  const list = Object.values(jobs).sort((a, b) => b.created - a.created);
  const clearFinished = async () => {
    await api.clearFinished();
    setJobs((prev) => Object.fromEntries(Object.entries(prev).filter(([, j]) => j.status === "waiting" || j.status === "processing")));
  };
  return { jobs: list, clearFinished };
}

/** Runs `load` now and every `ms` (0 = once). */
export function usePoll<T>(load: () => Promise<T>, ms: number, deps: unknown[] = []) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    let alive = true;
    const run = () =>
      load()
        .then((d) => alive && (setData(d), setError(null)))
        .catch((e) => alive && setError(String(e)));
    run();
    const t = ms > 0 ? setInterval(run, ms) : undefined;
    return () => {
      alive = false;
      if (t) clearInterval(t);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ms, tick, ...deps]);
  return { data, error, reload: () => setTick((x) => x + 1) };
}
