// Summary of the connections' state (top bar, Connections page).
import type { AbletonStatus, ObsStatus, VmStatus, WinAudioStatus, XTouchStatus } from "../lib/api";
import { VM_KIND_LABEL } from "../lib/actions";
import type { StatusTone } from "../components/ui";

export interface StatusSummary {
  tone: StatusTone;
  /** Short label (top bar). */
  label: string;
  /** One-line status sentence. */
  detail: string;
}

export function xtouchSummary(s: XTouchStatus | null): StatusSummary {
  if (s?.connected) return { tone: "ok", label: "X-Touch", detail: `Connected · ${s.inputPort ?? "USB"}` };
  if (s?.error) return { tone: "warn", label: "X-Touch", detail: s.error };
  return { tone: "idle", label: "X-Touch", detail: "Looking for it... (USB, MC mode)" };
}

export function vmSummary(s: VmStatus | null): StatusSummary {
  if (s?.connected && s.kind) {
    return { tone: "ok", label: VM_KIND_LABEL[s.kind].replace("Voicemeeter ", ""), detail: `Connected${s.version ? ` · v${s.version}` : ""}` };
  }
  if (s?.dllPath && !s.error) return { tone: "idle", label: "Voicemeeter", detail: "Closed: start Voicemeeter" };
  return { tone: "warn", label: "Voicemeeter", detail: s?.error ?? "Not detected" };
}

export function obsSummary(s: ObsStatus | null): StatusSummary {
  if (s?.connected) return { tone: "ok", label: "OBS", detail: `Connected${s.currentScene ? ` · ${s.currentScene}` : ""}` };
  if (s && !s.enabled) return { tone: "off", label: "OBS", detail: "Connection disabled" };
  return { tone: "idle", label: "OBS", detail: s?.error ?? "Looking for OBS..." };
}

export function abletonSummary(s: AbletonStatus | null): StatusSummary {
  if (s?.connected) return { tone: "ok", label: "Live", detail: "loopMIDI ports open" };
  if (s?.configured) return { tone: "warn", label: "Live", detail: s.error ?? "Ports not found (is loopMIDI running?)" };
  return { tone: "off", label: "Live", detail: "No ports chosen yet" };
}

export function winSummary(s: WinAudioStatus | null): StatusSummary {
  if (s?.available) {
    const n = s.apps.length;
    return { tone: "ok", label: "Windows", detail: `${n} audio application${n > 1 ? "s" : ""}` };
  }
  return { tone: "warn", label: "Windows", detail: s?.error ?? "Windows audio unavailable" };
}
