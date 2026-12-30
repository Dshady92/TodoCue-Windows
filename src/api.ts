import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  BoardResult,
  ConnectionBundle,
  CreateTaskInput,
  DesktopSettings,
  MoveTaskInput,
  ReminderCue,
  Task,
  UpdateTaskInput,
  VibeSummary,
} from "./types";

export const isTauri =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const defaultSettings: DesktopSettings = {
  language: "zh-CN",
  theme: "system",
  panelWidth: 360,
  panelHeight: 700,
  panelX: null,
  panelY: null,
  panelPinned: true,
  showInTaskbar: true,
  capsuleEnabled: true,
  vibeEnabled: true,
  vibeWindow: "weekly",
  capsuleEdge: "right",
  capsuleAnchor: 0.24,
  quietFullscreen: true,
  globalShortcut: "Alt+Shift+Space",
  autostart: false,
};

type FlyoutRequest = { usage: boolean; click: boolean; summary: VibeSummary | null };

export const api = {
  async getBoard(): Promise<BoardResult> {
    return invoke<BoardResult>("get_board");
  },
  async createTask(input: CreateTaskInput): Promise<Task> {
    return invoke<Task>("create_task", { input });
  },
  async updateTask(id: string, input: UpdateTaskInput): Promise<Task> {
    return invoke<Task>("update_task", { id, input });
  },
  async completeTask(id: string, expectedVersion?: number): Promise<Task> {
    return invoke<Task>("complete_task", { id, expectedVersion });
  },
  async reopenTask(id: string, expectedVersion?: number): Promise<Task> {
    return invoke<Task>("reopen_task", { id, expectedVersion });
  },
  async cancelTask(id: string, expectedVersion?: number): Promise<Task> {
    return invoke<Task>("cancel_task", { id, expectedVersion });
  },
  async snoozeTask(
    id: string,
    minutes = 10,
    expectedVersion?: number,
  ): Promise<Task> {
    return invoke<Task>("snooze_task", {
      id,
      input: { minutes, expectedVersion },
    });
  },
  async deleteTask(id: string, expectedVersion?: number): Promise<Task> {
    return invoke<Task>("delete_task", { id, expectedVersion });
  },
  async moveTask(id: string, input: MoveTaskInput): Promise<BoardResult> {
    return invoke<BoardResult>("move_task", { id, input });
  },
  async undoOrder(): Promise<BoardResult> {
    return invoke<BoardResult>("undo_order");
  },
  async resetOrder(view?: string): Promise<BoardResult> {
    return invoke<BoardResult>("reset_order", { view: view ?? null });
  },
  async getSettings(): Promise<DesktopSettings> {
    if (!isTauri) return defaultSettings;
    return invoke<DesktopSettings>("get_settings");
  },
  async saveSettings(next: DesktopSettings): Promise<DesktopSettings> {
    if (!isTauri) return next;
    return invoke<DesktopSettings>("save_settings", { next });
  },
  async getConnectionInfo(): Promise<ConnectionBundle> {
    return invoke<ConnectionBundle>("get_connection_info");
  },
  async showPanel(focus = true, route?: string): Promise<void> {
    if (!isTauri) return;
    return invoke("panel_show", { focus, route: route ?? null });
  },
  async hidePanel(): Promise<void> {
    if (!isTauri) return;
    return invoke("panel_hide");
  },
  async snapPanelRight(): Promise<void> {
    if (!isTauri) return;
    return invoke("panel_snap_right");
  },
  async startCapsuleDrag(): Promise<void> {
    if (!isTauri) return;
    return invoke("capsule_start_drag");
  },
  async presentCapsule(args: {
    expanded: boolean;
    autoHide: boolean;
    interactive: boolean;
    width: number;
    height: number;
  }): Promise<void> {
    if (!isTauri) return;
    return invoke<void>("capsule_present", { args });
  },
  openFlyout(request: FlyoutRequest) {
    return emitTo("flyout", "capsule:open", request);
  },
  onOpenFlyout(cb: (request: FlyoutRequest) => void) {
    return listen<FlyoutRequest>("capsule:open", e => cb(e.payload));
  },
  updateFlyoutUsage(summary: VibeSummary) {
    return emitTo("flyout", "capsule:usage", summary);
  },
  onFlyoutUsage(cb: (summary: VibeSummary) => void) {
    return listen<VibeSummary>("capsule:usage", e => cb(e.payload));
  },
  async getVibeUsage(): Promise<VibeSummary> {
    return invoke<VibeSummary>("get_vibe_usage");
  },
  async openVibeBar(): Promise<void> {
    return invoke("open_vibebar");
  },
  async openDataFolder(): Promise<void> {
    if (!isTauri) return;
    return invoke("open_data_folder");
  },
  async sendTestNotification(): Promise<void> {
    if (!isTauri) return;
    return invoke("send_test_notification");
  },
  async startDragging(): Promise<void> {
    if (!isTauri) return;
    await getCurrentWindow().startDragging();
  },
  async startResizeDragging(
    direction:
      | "East"
      | "North"
      | "NorthEast"
      | "NorthWest"
      | "South"
      | "SouthEast"
      | "SouthWest"
      | "West",
  ): Promise<void> {
    if (!isTauri) return;
    await getCurrentWindow().startResizeDragging(direction);
  },
  onRuntimeEvent(cb: () => void): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen("runtime:event", cb);
  },
  onSettingsChanged(cb: (s: DesktopSettings) => void): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen<DesktopSettings>("settings:changed", (ev) => cb(ev.payload));
  },
  onPanelRoute(cb: (route: string) => void): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen<string>("panel:route", (ev) => cb(ev.payload));
  },
  onCapsuleOutside(cb: () => void): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen("capsule:outside", cb);
  },
  onReminderCue(cb: (cue: ReminderCue) => void): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen<ReminderCue>("reminder:cue", (ev) => cb(ev.payload));
  },
};

export function localTodayYmd(timeZone?: string, now = new Date()): string {
  if (timeZone) {
    try {
      const parts = new Intl.DateTimeFormat("en-US", {
        timeZone,
        year: "numeric",
        month: "2-digit",
        day: "2-digit",
      }).formatToParts(now);
      const y = parts.find((p) => p.type === "year")?.value;
      const m = parts.find((p) => p.type === "month")?.value;
      const d = parts.find((p) => p.type === "day")?.value;
      if (y && m && d) return `${y}-${m}-${d}`;
    } catch {
      // Fall back to system local date.
    }
  }
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

export function addDaysYmd(ymd: string, delta: number): string {
  const [y, m, d] = ymd.split("-").map(Number);
  const dt = new Date(y, m - 1, d + delta);
  const yyyy = dt.getFullYear();
  const mm = String(dt.getMonth() + 1).padStart(2, "0");
  const dd = String(dt.getDate()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd}`;
}

export function formatIsoToLocalTime(iso: string | null): string | null {
  if (!iso) return null;
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return null;
  return `${String(dt.getHours()).padStart(2, "0")}:${String(dt.getMinutes()).padStart(2, "0")}`;
}

export function formatIsoToLocalDateTimeInput(iso: string | null): string {
  if (!iso) return "";
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return "";
  const y = dt.getFullYear();
  const m = String(dt.getMonth() + 1).padStart(2, "0");
  const d = String(dt.getDate()).padStart(2, "0");
  const hh = String(dt.getHours()).padStart(2, "0");
  const mm = String(dt.getMinutes()).padStart(2, "0");
  return `${y}-${m}-${d}T${hh}:${mm}`;
}

export function formatIsoToLocalDate(iso: string | null): string | null {
  if (!iso) return null;
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return null;
  const y = dt.getFullYear();
  const m = String(dt.getMonth() + 1).padStart(2, "0");
  const d = String(dt.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}
