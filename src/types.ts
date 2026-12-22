export type Priority = "none" | "low" | "medium" | "high";
export type TaskStatus = "todo" | "done" | "cancelled" | "skipped";
export type DockEdge = "top" | "left" | "right";
export type ThemeMode = "system" | "light" | "dark";
export type Language = "zh-CN" | "en";
export type TabView = "today" | "upcoming" | "all";

export interface AttachmentMeta {
  id: string;
  taskId: string;
  name: string;
  mediaType: string;
  size: number;
  sha256: string;
  createdAt: string;
}

export interface Task {
  id: string;
  title: string;
  notes: string | null;
  project: string | null;
  priority: Priority;
  estimateMinutes: number | null;
  scheduledDate: string | null;
  scheduledAt: string | null;
  dueDate: string | null;
  dueAt: string | null;
  reminderAt: string | null;
  timezone: string;
  status: TaskStatus;
  completedAt: string | null;
  seriesId: string | null;
  occurrenceDate: string | null;
  version: number;
  createdAt: string;
  updatedAt: string;
  attachments: AttachmentMeta[];
}

export interface ContextInfo {
  now: string;
  timezone: string;
  today: string;
  localNow: string;
  weekday: number;
  runtimeVersion: string;
}

export interface TodayItem {
  task: Task;
  reasons: string[];
  section: "overdue" | "must" | "scheduled";
}

export interface TodayResult {
  date: string;
  timezone: string;
  now: string;
  remaining: number;
  items: TodayItem[];
  completed: Task[];
}

export interface NextCandidate {
  task: Task;
  group: "overdue" | "due_today" | "scheduled_reached" | "unscheduled";
  reason: string;
}

export interface NextResult {
  now: string;
  timezone: string;
  next: NextCandidate | null;
  candidates: NextCandidate[];
}

export interface OrderedGroup {
  view: TabView;
  key: string;
  taskIds: string[];
}

export interface OrderingState {
  revision: number;
  groups: OrderedGroup[];
  canUndo: boolean;
  hasCustomOrder: boolean;
}

export interface BoardResult {
  context: ContextInfo;
  today: TodayResult;
  next: NextResult;
  tasks: Task[];
  projects: string[];
  ordering: OrderingState;
}

export interface DesktopSettings {
  language: Language;
  theme: ThemeMode;
  panelWidth: number;
  panelHeight: number;
  panelX?: number | null;
  panelY?: number | null;
  panelPinned: boolean;
  showInTaskbar: boolean;
  capsuleEnabled: boolean;
  vibeEnabled: boolean;
  vibeWindow: "weekly" | "five_hour";
  capsuleEdge: DockEdge;
  capsuleAnchor?: number;
  quietFullscreen: boolean;
  globalShortcut: string;
  autostart: boolean;
}

export interface VibeMetric {
  remaining_percent: number;
  resets_in: string | null;
}
export interface VibeQuota {
  plan: string | null;
  fetched_at: string;
  weekly: VibeMetric | null;
  five_hour: VibeMetric | null;
}
export interface VibeSummary {
  provider: string;
  quota: VibeQuota | null;
  background: boolean | null;
  usage: {
    updated_at: string;
    total_tokens: number;
    turns: number;
    hit_percent: number | null;
  } | null;
}

export interface ConnectionInfo {
  baseUrl: string;
  token: string;
  pid: number;
  startedAt: string;
  runtimeVersion: string;
}

export interface ConnectionBundle {
  home: string;
  databasePath: string;
  connection: ConnectionInfo | null;
}

export interface ReminderCue {
  reminderId: string;
  taskId: string;
  title: string;
  project?: string | null;
  fireAt: string;
  late: boolean;
}

export interface CreateTaskInput {
  title: string;
  notes?: string | null;
  project?: string | null;
  priority?: Priority;
  estimateMinutes?: number | null;
  scheduledDate?: string | null;
  scheduledAt?: string | null;
  dueDate?: string | null;
  dueAt?: string | null;
  reminderAt?: string | null;
  timezone?: string;
}

export interface UpdateTaskInput {
  expectedVersion?: number;
  title?: string;
  notes?: string | null;
  project?: string | null;
  priority?: Priority;
  estimateMinutes?: number | null;
  scheduledDate?: string | null;
  scheduledAt?: string | null;
  dueDate?: string | null;
  dueAt?: string | null;
  reminderAt?: string | null;
}

export interface MoveTaskInput {
  view: TabView;
  groupKey: string;
  orderedIds: string[];
  targetDate?: string | null;
  targetProject?: string | null;
}
