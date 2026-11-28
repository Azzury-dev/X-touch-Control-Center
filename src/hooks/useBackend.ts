import { useCallback, useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  api,
  events,
  subscribe,
  type AbletonStatus,
  type AppConfig,
  type ControlId,
  type ObsStatus,
  type MidiLogEntry,
  type SurfaceSnapshot,
  type VmStatus,
  type WinAudioStatus,
  type XTouchStatus,
} from "../lib/api";

/** An initial value read through a command, then kept up to date by an event. */
function useLive<T>(load: () => Promise<T>, listen: (cb: (value: T) => void) => Promise<UnlistenFn>): T | null {
  const [value, setValue] = useState<T | null>(null);
  // `load` and `listen` are stable module-level functions, so one subscription is enough.
  useEffect(() => {
    const unsubscribe = subscribe(listen(setValue));
    load().then(setValue).catch(console.error);
    return unsubscribe;
  }, []);
  return value;
}

export const useXTouchStatus = () => useLive<XTouchStatus>(api.getXTouchStatus, events.onXTouchStatus);
export const useVmStatus = () => useLive<VmStatus>(api.getVmStatus, events.onVmStatus);
export const useObsStatus = () => useLive<ObsStatus>(api.getObsStatus, events.onObsStatus);
export const useAbletonStatus = () => useLive<AbletonStatus>(api.getAbletonStatus, events.onAbletonStatus);
export const useWinAudioStatus = () => useLive<WinAudioStatus>(api.getWinAudioStatus, events.onWinAudioStatus);
export const useSurface = () => useLive<SurfaceSnapshot>(api.getSurface, events.onSurface);
export const useConfig = () => useLive<AppConfig>(api.getConfig, events.onConfig);

/** Calls `cb` every time a physical control is touched on the surface. */
export function useControlActivity(cb: (control: ControlId) => void) {
  const ref = useRef(cb);
  ref.current = cb;
  useEffect(() => subscribe(events.onControlActivity(({ control }) => ref.current(control))), []);
}

const LOG_MAX = 500;

/** MIDI log (the last 500 entries). */
export function useMidiLog() {
  const [entries, setEntries] = useState<MidiLogEntry[]>([]);
  const [paused, setPausedState] = useState(false);
  const pausedRef = useRef(false);

  useEffect(
    () =>
      subscribe(
        events.onMidiLog((batch) => {
          if (pausedRef.current) return;
          setEntries((prev) => {
            const next = prev.concat(batch);
            return next.length > LOG_MAX ? next.slice(next.length - LOG_MAX) : next;
          });
        }),
      ),
    [],
  );

  const setPaused = useCallback((value: boolean) => {
    pausedRef.current = value;
    setPausedState(value);
  }, []);
  const clear = useCallback(() => setEntries([]), []);

  return { entries, paused, setPaused, clear };
}
