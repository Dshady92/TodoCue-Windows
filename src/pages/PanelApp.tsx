import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  Check,
  Minus,
  Pin,
  PinOff,
  Plus,
  Search,
  Settings,
  X,
} from "lucide-react";
import {
  addDaysYmd,
  api,
  defaultSettings,
  formatIsoToLocalDate,
  isTauri,
  localTodayYmd,
} from "../api";
import { CueMark, DialGauge } from "../components/DialWidgets";
import { QuickAdd } from "../components/QuickAdd";
import { SettingsView } from "../components/SettingsView";
import { TaskEditor } from "../components/TaskEditor";
import { TaskRow } from "../components/TaskRow";
import { dict } from "../i18n";
import type {
  BoardResult,
  CreateTaskInput,
  DesktopSettings,
  TabView,
  Task,
  UpdateTaskInput,
} from "../types";

type Route =
  | { kind: "list" }
  | { kind: "new"; initialTitle?: string }
  | { kind: "edit"; taskId: string }
  | { kind: "settings" };

interface ToastMsg {
  text: string;
  undo?: () => Promise<void>;
}

export function PanelApp() {
  const [board, setBoard] = useState<BoardResult | null>(null);
  const [settings, setSettings] = useState<DesktopSettings>(defaultSettings);
  const [tab, setTab] = useState<TabView>("today");
  const [route, setRoute] = useState<Route>({ kind: "list" });
  const [quickDraft, setQuickDraft] = useState("");
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [toast, setToast] = useState<ToastMsg | null>(null);
  const toastTimer = useRef<number | null>(null);

  // Pointer-events drag-and-drop state (works 100% reliably in Windows WebView2)
  const [dragState, setDragState] = useState<{
    task: Task;
    view: TabView;
    groupKey: string;
    x: number;
    y: number;
    targetTaskId: string | null;
    targetGroupKey: string | null;
    position: "before" | "after";
  } | null>(null);
  const dragStateRef = useRef<typeof dragState>(null);
  dragStateRef.current = dragState;
  const listScrollRef = useRef<HTMLDivElement>(null);

  const lang = settings.language;
  const t = dict(lang);

  const showToast = useCallback((text: string, undo?: () => Promise<void>) => {
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    setToast({ text, undo });
    toastTimer.current = window.setTimeout(() => setToast(null), 4500);
  }, []);

  const refreshBoard = useCallback(async () => {
    try {
      const b = await api.getBoard();
      setBoard(b);
    } catch {
      // ignore transient errors
    }
  }, []);

  // Theme application
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const resolved =
        settings.theme === "system"
          ? mq.matches
            ? "dark"
            : "light"
          : settings.theme;
      document.documentElement.setAttribute("data-theme", resolved);
    };
    apply();
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [settings.theme]);

  // Initial load & live event subscriptions
  useEffect(() => {
    void api.getSettings().then(setSettings);
    void refreshBoard();

    let u1: (() => void) | undefined;
    let u2: (() => void) | undefined;
    let u3: (() => void) | undefined;

    void api.onRuntimeEvent(() => void refreshBoard()).then((fn) => (u1 = fn));
    void api.onSettingsChanged((s) => setSettings(s)).then((fn) => (u2 = fn));
    void api
      .onPanelRoute((r) => {
        void refreshBoard();
        if (r === "new_task") setRoute({ kind: "new" });
        else if (r === "settings") setRoute({ kind: "settings" });
        else if (r.startsWith("task:"))
          setRoute({ kind: "edit", taskId: r.slice(5) });
        else setRoute({ kind: "list" });
      })
      .then((fn) => (u3 = fn));

    const onFocus = () => void refreshBoard();
    const onVisibility = () => {
      if (!document.hidden) void refreshBoard();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibility);

    return () => {
      u1?.();
      u2?.();
      u3?.();
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [refreshBoard]);

  // Panel keyboard shortcuts (Windows Ctrl-based)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (e.key === "Escape") {
        if (searchOpen) {
          setSearchOpen(false);
          setSearchQuery("");
        } else if (route.kind !== "list") {
          setRoute({ kind: "list" });
        } else if (!settings.panelPinned) {
          void api.hidePanel();
        }
        return;
      }
      if (!mod) return;
      const k = e.key.toLowerCase();
      if (k === "n") {
        e.preventDefault();
        setRoute({ kind: "new", initialTitle: quickDraft });
      } else if (k === "f") {
        e.preventDefault();
        setRoute({ kind: "list" });
        setSearchOpen(true);
      } else if (k === ",") {
        e.preventDefault();
        setRoute({ kind: "settings" });
      } else if (k === "z" && toast?.undo) {
        const active = document.activeElement;
        if (
          active &&
          (active.tagName === "INPUT" || active.tagName === "TEXTAREA")
        ) {
          return;
        }
        e.preventDefault();
        const fn = toast.undo;
        setToast(null);
        void fn();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [quickDraft, route.kind, searchOpen, settings.panelPinned, toast]);

  const todayDate = localTodayYmd(board?.context.timezone);

  // Task operations
  const handleQuickAdd = async (title: string) => {
    if (!isTauri) {
      showToast(
        lang === "en"
          ? "Browser preview only — please use the TodoCue desktop window"
          : "当前在浏览器中打开，请使用 TodoCue 桌面窗口操作",
      );
      throw new Error("not-tauri");
    }
    try {
      await api.createTask({
        title,
        scheduledDate: localTodayYmd(board?.context.timezone),
      });
      await refreshBoard();
    } catch (err) {
      showToast(`${lang === "en" ? "Create failed: " : "创建失败："}${String(err)}`);
      throw err;
    }
  };

  const handleCreate = async (input: CreateTaskInput) => {
    await api.createTask(input);
    setQuickDraft("");
    await refreshBoard();
  };

  const handleUpdate = async (id: string, input: UpdateTaskInput) => {
    await api.updateTask(id, input);
    await refreshBoard();
  };

  const handleToggleComplete = async (task: Task) => {
    if (task.status === "done") {
      await api.reopenTask(task.id, task.version);
      showToast(t.reopenToast);
    } else {
      const done = await api.completeTask(task.id, task.version);
      showToast(t.doneToast, async () => {
        await api.reopenTask(done.id, done.version);
        await refreshBoard();
      });
    }
    await refreshBoard();
  };

  const handleRescheduleTomorrow = async (task: Task) => {
    const tmrw = addDaysYmd(localTodayYmd(board?.context.timezone), 1);
    await api.updateTask(task.id, {
      expectedVersion: task.version,
      scheduledDate: tmrw,
      scheduledAt: null,
    });
    showToast(t.rescheduledTomorrow);
    await refreshBoard();
  };

  const handleDelete = async (task: Task) => {
    await api.deleteTask(task.id, task.version);
    showToast(t.deletedToast);
    await refreshBoard();
  };

  const handleSaveSettings = async (next: DesktopSettings) => {
    const saved = await api.saveSettings(next);
    setSettings(saved);
  };

  // Filtered lists & grouping for Today / Upcoming / All
  const qLower = searchQuery.trim().toLowerCase();
  const matchesSearch = useCallback(
    (task: Task) => {
      if (!qLower) return true;
      return (
        task.title.toLowerCase().includes(qLower) ||
        (task.notes?.toLowerCase().includes(qLower) ?? false) ||
        (task.project?.toLowerCase().includes(qLower) ?? false)
      );
    },
    [qLower],
  );

  const orderingMap = useMemo(() => {
    const map = new Map<string, string[]>();
    if (!board) return map;
    for (const g of board.ordering.groups) {
      map.set(`${g.view}:${g.key}`, g.taskIds);
    }
    return map;
  }, [board]);

  const sortByCustomOrder = useCallback(
    (view: TabView, key: string, list: Task[]) => {
      const order = orderingMap.get(`${view}:${key}`);
      if (!order || order.length === 0) return list;
      const pos = new Map(order.map((id, idx) => [id, idx]));
      return [...list].sort(
        (a, b) =>
          (pos.get(a.id) ?? Number.MAX_SAFE_INTEGER) -
          (pos.get(b.id) ?? Number.MAX_SAFE_INTEGER),
      );
    },
    [orderingMap],
  );

  const upcomingGroups = useMemo(() => {
    if (!board) return [];
    const map = new Map<string, Task[]>();
    for (const task of board.tasks) {
      if (task.status !== "todo" || !matchesSearch(task)) continue;
      const d =
        task.scheduledDate ??
        formatIsoToLocalDate(task.scheduledAt) ??
        task.dueDate ??
        formatIsoToLocalDate(task.dueAt);
      if (!d || d <= todayDate) continue;
      const arr = map.get(d) ?? [];
      arr.push(task);
      map.set(d, arr);
    }
    return Array.from(map.entries())
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([date, tasks]) => ({
        key: date,
        label: date === addDaysYmd(todayDate, 1) ? `${t.tomorrowBtn} · ${date}` : date,
        tasks: sortByCustomOrder("upcoming", date, tasks),
      }));
  }, [board, matchesSearch, sortByCustomOrder, t.tomorrowBtn, todayDate]);

  const allGroups = useMemo(() => {
    if (!board) return [];
    const map = new Map<string, Task[]>();
    for (const task of board.tasks) {
      if (task.status !== "todo" || !matchesSearch(task)) continue;
      const key = task.project ?? "__none__";
      const arr = map.get(key) ?? [];
      arr.push(task);
      map.set(key, arr);
    }
    return Array.from(map.entries())
      .sort(([a], [b]) => {
        if (a === "__none__") return 1;
        if (b === "__none__") return -1;
        return a.localeCompare(b);
      })
      .map(([key, tasks]) => ({
        key,
        label: key === "__none__" ? t.noProject : key,
        tasks: sortByCustomOrder("all", key, tasks),
      }));
  }, [board, matchesSearch, sortByCustomOrder, t.noProject]);

  const todaySections = useMemo(() => {
    if (!board) return [];
    const bySec: Record<"overdue" | "must" | "scheduled", Task[]> = {
      overdue: [],
      must: [],
      scheduled: [],
    };
    for (const item of board.today.items) {
      if (!matchesSearch(item.task)) continue;
      bySec[item.section].push(item.task);
    }
    return [
      { key: "overdue", label: t.overdue, tone: "overdue", tasks: bySec.overdue },
      { key: "must", label: t.must, tone: "must", tasks: bySec.must },
      { key: "scheduled", label: t.scheduled, tone: "", tasks: bySec.scheduled },
    ].filter((s) => s.tasks.length > 0);
  }, [board, matchesSearch, t.must, t.overdue, t.scheduled]);

  const todayCompleted = useMemo(() => {
    if (!board) return [];
    return board.today.completed.filter(matchesSearch);
  }, [board, matchesSearch]);

  const currentGroupsForTab = useCallback(
    (v: TabView): { key: string; tasks: Task[] }[] => {
      if (v === "today") return todaySections;
      if (v === "upcoming") return upcomingGroups;
      return allGroups;
    },
    [allGroups, todaySections, upcomingGroups],
  );

  // Start pointer drag from a task's grip handle
  const startTaskDrag = useCallback(
    (e: React.PointerEvent, view: TabView, groupKey: string, task: Task) => {
      const initial = {
        task,
        view,
        groupKey,
        x: e.clientX,
        y: e.clientY,
        targetTaskId: null as string | null,
        targetGroupKey: null as string | null,
        position: "before" as "before" | "after",
      };
      setDragState(initial);
      dragStateRef.current = initial;

      const onMove = (ev: PointerEvent) => {
        const cur = dragStateRef.current;
        if (!cur) return;
        const container = listScrollRef.current;
        let targetTaskId: string | null = null;
        let targetGroupKey: string | null = null;
        let position: "before" | "after" = "before";

        if (container) {
          const rows = Array.from(
            container.querySelectorAll<HTMLElement>("[data-task-id]"),
          );
          let bestDist = Infinity;
          for (const el of rows) {
            const tid = el.dataset.taskId;
            const gkey = el.dataset.groupKey;
            if (!tid || !gkey) continue;
            // Today only reorders within the same section
            if (cur.view === "today" && gkey !== cur.groupKey) continue;
            const rect = el.getBoundingClientRect();
            const mid = rect.top + rect.height / 2;
            const dist = Math.abs(ev.clientY - mid);
            if (dist < bestDist) {
              bestDist = dist;
              targetTaskId = tid;
              targetGroupKey = gkey;
              position = ev.clientY < mid ? "before" : "after";
            }
          }
        }

        const updated = {
          ...cur,
          x: ev.clientX,
          y: ev.clientY,
          targetTaskId,
          targetGroupKey,
          position,
        };
        dragStateRef.current = updated;
        setDragState(updated);
      };

      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onUp);
        document.body.style.cursor = "";

        const final = dragStateRef.current;
        dragStateRef.current = null;
        setDragState(null);

        if (
          !final ||
          !final.targetTaskId ||
          !final.targetGroupKey ||
          final.targetTaskId === final.task.id
        ) {
          return;
        }

        const groups = currentGroupsForTab(final.view);
        const grp = groups.find((g) => g.key === final.targetGroupKey);
        if (!grp) return;

        const ids = grp.tasks
          .map((x) => x.id)
          .filter((id) => id !== final.task.id);
        const targetIdx = ids.indexOf(final.targetTaskId);
        if (targetIdx < 0) return;
        const insertIdx = final.position === "after" ? targetIdx + 1 : targetIdx;
        ids.splice(insertIdx, 0, final.task.id);

        void api
          .moveTask(final.task.id, {
            view: final.view,
            groupKey: final.targetGroupKey,
            orderedIds: ids,
            targetDate:
              final.view === "upcoming" &&
              final.groupKey !== final.targetGroupKey
                ? final.targetGroupKey
                : undefined,
            targetProject:
              final.view === "all" && final.groupKey !== final.targetGroupKey
                ? final.targetGroupKey === "__none__"
                  ? null
                  : final.targetGroupKey
                : undefined,
          })
          .then(setBoard)
          .catch((err) => showToast(String(err)));
      };

      document.body.style.cursor = "grabbing";
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onUp);
    },
    [currentGroupsForTab, showToast],
  );

  // Header numeral & label
  const openCount = board?.tasks.filter((x) => x.status === "todo").length ?? 0;
  const upcomingTotal = upcomingGroups.reduce((s, g) => s + g.tasks.length, 0);
  const heroNumeral =
    tab === "today"
      ? (board?.today.remaining ?? 0)
      : tab === "upcoming"
        ? upcomingTotal
        : openCount;
  const heroLabel =
    tab === "today"
      ? t.leftToday
      : tab === "upcoming"
        ? t.upcomingCount
        : t.allCount;

  const editingTask =
    route.kind === "edit"
      ? (board?.tasks.find((x) => x.id === route.taskId) ?? null)
      : null;

  const totalToday =
    (board?.today.remaining ?? 0) + (board?.today.completed.length ?? 0);
  const doneToday = board?.today.completed.length ?? 0;

  return (
    <div className="panel-viewport">
      {/* Frameless Windows Resize Handles */}
      <div
        className="resize-handle resize-w"
        onMouseDown={() => void api.startResizeDragging("West")}
      />
      <div
        className="resize-handle resize-e"
        onMouseDown={() => void api.startResizeDragging("East")}
      />
      <div
        className="resize-handle resize-s"
        onMouseDown={() => void api.startResizeDragging("South")}
      />
      <div
        className="resize-handle resize-sw"
        onMouseDown={() => void api.startResizeDragging("SouthWest")}
      />
      <div
        className="resize-handle resize-se"
        onMouseDown={() => void api.startResizeDragging("SouthEast")}
      />

      <div
        className="panel-shell"
        onMouseDown={(e) => {
          if (e.button !== 0) return;
          if (e.target === e.currentTarget) {
            e.preventDefault();
            void api.startDragging();
          }
        }}
      >
        {/* 1. Graphite Dial Header Tile (drag anywhere except buttons/inputs) */}
        <header
          className="tile graphite header-tile"
          onMouseDown={(e) => {
            if (e.button !== 0) return;
            const target = e.target as HTMLElement | null;
            if (target?.closest("button, input, textarea, select, a")) return;
            e.preventDefault();
            void api.startDragging();
          }}
        >
          <div className="brand-bar">
            {route.kind !== "list" ? (
              <button
                type="button"
                className="icon-btn"
                onClick={() => setRoute({ kind: "list" })}
                title={t.back}
              >
                <ArrowLeft size={14} />
              </button>
            ) : null}

            <div className="brand-drag">
              <CueMark size={20} />
              <span className="brand-title">
                {route.kind === "settings"
                  ? t.settings
                  : route.kind === "new"
                    ? t.newTask
                    : route.kind === "edit"
                      ? t.editTask
                      : "TodoCue"}
              </span>
            </div>

            <div className="header-actions">
              {route.kind === "list" && (
                <>
                  <button
                    type="button"
                    className={`icon-btn ${searchOpen ? "active" : ""}`}
                    onClick={() => {
                      setSearchOpen((v) => !v);
                      if (searchOpen) setSearchQuery("");
                    }}
                    title="Ctrl+F"
                  >
                    <Search size={13} />
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() =>
                      setRoute({ kind: "new", initialTitle: quickDraft })
                    }
                    title={`${t.newTask} (Ctrl+N)`}
                  >
                    <Plus size={14} />
                  </button>
                </>
              )}
              <button
                type="button"
                className={`icon-btn ${settings.panelPinned ? "active" : ""}`}
                onClick={() =>
                  void handleSaveSettings({
                    ...settings,
                    panelPinned: !settings.panelPinned,
                  })
                }
                title={t.pinOnTop}
              >
                {settings.panelPinned ? <Pin size={13} /> : <PinOff size={13} />}
              </button>
              <button
                type="button"
                className={`icon-btn ${route.kind === "settings" ? "active" : ""}`}
                onClick={() =>
                  setRoute(
                    route.kind === "settings"
                      ? { kind: "list" }
                      : { kind: "settings" },
                  )
                }
                title={`${t.settings} (Ctrl+,)`}
              >
                <Settings size={13} />
              </button>
              <button
                type="button"
                className="icon-btn"
                onClick={() => void api.hidePanel()}
                title="Hide to tray"
              >
                <Minus size={14} />
              </button>
            </div>
          </div>

          {route.kind === "list" && (
            <>
              <div className="instrument">
                <span className="numeral">{heroNumeral}</span>
                <span className="instrument-label">{heroLabel}</span>
                <time className="instrument-date">{todayDate}</time>
              </div>

              <nav className="dot-tabs">
                {(
                  [
                    ["today", t.today],
                    ["upcoming", t.upcoming],
                    ["all", t.all],
                  ] as [TabView, string][]
                ).map(([key, label]) => (
                  <button
                    key={key}
                    type="button"
                    className={`dot-tab ${tab === key ? "active" : ""}`}
                    onClick={() => setTab(key)}
                  >
                    <span className="tab-dot" />
                    {label}
                  </button>
                ))}
              </nav>

              {searchOpen && (
                <div className="search-bar">
                  <Search size={13} color="#9a9da3" />
                  <input
                    autoFocus
                    value={searchQuery}
                    placeholder={t.searchPlaceholder}
                    onChange={(e) => setSearchQuery(e.target.value)}
                  />
                  {searchQuery && (
                    <button
                      type="button"
                      onClick={() => setSearchQuery("")}
                      style={{ color: "#9a9da3" }}
                    >
                      <X size={13} />
                    </button>
                  )}
                </div>
              )}
            </>
          )}
        </header>

        {/* 2. Route Content */}
        {!isTauri && (
          <div
            style={{
              padding: "8px 14px",
              borderRadius: 16,
              background: "rgba(242, 106, 46, 0.16)",
              border: "1px solid rgba(242, 106, 46, 0.45)",
              fontSize: 12,
              color: "var(--text)",
              flexShrink: 0,
            }}
          >
            {lang === "en"
              ? "Opened in web browser — local Rust backend is unavailable. Please use the TodoCue desktop window."
              : "当前是在浏览器中打开（无法调用本机 Rust 后端），请切换到 TodoCue 桌面窗口使用。"}
          </div>
        )}
        {route.kind === "settings" ? (
          <SettingsView
            settings={settings}
            onSave={handleSaveSettings}
            onClose={() => setRoute({ kind: "list" })}
          />
        ) : route.kind === "new" || route.kind === "edit" ? (
          <TaskEditor
            lang={lang}
            today={todayDate}
            projects={board?.projects ?? []}
            task={editingTask}
            initialTitle={route.kind === "new" ? route.initialTitle : ""}
            onCancel={() => setRoute({ kind: "list" })}
            onCreate={handleCreate}
            onUpdate={handleUpdate}
            onToggleComplete={handleToggleComplete}
            onDelete={handleDelete}
          />
        ) : (
          <>
            {/* Frost NEXT Card (Today view) */}
            {tab === "today" && !searchQuery && (
              <section className="tile frost next-tile">
                <div className="next-body">
                  <span className="next-eyebrow">{t.nextLabel}</span>
                  {board?.next.next ? (
                    <>
                      <div
                        className="next-title"
                        onClick={() =>
                          setRoute({
                            kind: "edit",
                            taskId: board.next.next!.task.id,
                          })
                        }
                      >
                        {board.next.next.task.title}
                      </div>
                      <div className="next-meta">
                        <span>{board.next.next.reason}</span>
                        {board.next.next.task.project && (
                          <span>· {board.next.next.task.project}</span>
                        )}
                      </div>
                      <div className="next-actions">
                        <button
                          type="button"
                          className="pill-btn"
                          onClick={() =>
                            void handleToggleComplete(board.next.next!.task)
                          }
                        >
                          <span className="pill-btn-disc">
                            <Check size={12} strokeWidth={2.6} />
                          </span>
                          {t.complete}
                        </button>
                        <button
                          type="button"
                          className="pill-btn-outline"
                          onClick={() =>
                            setRoute({
                              kind: "edit",
                              taskId: board.next.next!.task.id,
                            })
                          }
                        >
                          {t.addDetails}
                        </button>
                      </div>
                    </>
                  ) : (
                    <>
                      <div className="next-title">{t.allClearTitle}</div>
                      <div className="next-meta">{t.allClearSub}</div>
                    </>
                  )}
                </div>
                <DialGauge completed={doneToday} total={totalToday} />
              </section>
            )}

            {/* Graphite Task List Tile */}
            <main className="tile graphite list-tile">
              {board &&
                (board.ordering.canUndo || board.ordering.hasCustomOrder) && (
                  <div className="order-toolbar">
                    {board.ordering.canUndo && (
                      <button
                        type="button"
                        className="mini-chip-btn"
                        onClick={async () => setBoard(await api.undoOrder())}
                      >
                        {t.undoOrder}
                      </button>
                    )}
                    {board.ordering.hasCustomOrder && (
                      <button
                        type="button"
                        className="mini-chip-btn"
                        onClick={async () =>
                          setBoard(await api.resetOrder(tab))
                        }
                      >
                        {t.resetOrder}
                      </button>
                    )}
                  </div>
                )}

              <div className="list-scroll" ref={listScrollRef}>
                {tab === "today" && (
                  <>
                    {todaySections.map((sec) => (
                      <div key={sec.key} className="section-block">
                        <div className={`section-header ${sec.tone}`}>
                          <span>{sec.label}</span>
                          <span className="section-count">
                            {sec.tasks.length}
                          </span>
                        </div>
                        {sec.tasks.map((task) => (
                          <TaskRow
                            key={task.id}
                            task={task}
                            lang={lang}
                            today={todayDate}
                            groupKey={sec.key}
                            draggable
                            isDragging={dragState?.task.id === task.id}
                            dropPosition={
                              dragState?.targetTaskId === task.id &&
                              dragState.task.id !== task.id
                                ? dragState.position
                                : null
                            }
                            onSelect={(tk) =>
                              setRoute({ kind: "edit", taskId: tk.id })
                            }
                            onToggleComplete={(tk) =>
                              void handleToggleComplete(tk)
                            }
                            onRescheduleTomorrow={(tk) =>
                              void handleRescheduleTomorrow(tk)
                            }
                            onGripPointerDown={(e, tk) =>
                              startTaskDrag(e, "today", sec.key, tk)
                            }
                          />
                        ))}
                      </div>
                    ))}

                    {todayCompleted.length > 0 && (
                      <div className="section-block">
                        <div className="section-header">
                          <span>{t.completedToday}</span>
                          <span className="section-count">
                            {todayCompleted.length}
                          </span>
                        </div>
                        {todayCompleted.map((task) => (
                          <TaskRow
                            key={task.id}
                            task={task}
                            lang={lang}
                            today={todayDate}
                            onSelect={(tk) =>
                              setRoute({ kind: "edit", taskId: tk.id })
                            }
                            onToggleComplete={(tk) =>
                              void handleToggleComplete(tk)
                            }
                          />
                        ))}
                      </div>
                    )}

                    {todaySections.length === 0 &&
                      todayCompleted.length === 0 && (
                        <div className="empty-state">
                          <CueMark size={26} />
                          <span>
                            {searchQuery ? t.emptySearch : t.emptyList}
                          </span>
                        </div>
                      )}
                  </>
                )}

                {tab === "upcoming" && (
                  <>
                    {upcomingGroups.map((grp) => (
                      <div key={grp.key} className="section-block">
                        <div className="section-header">
                          <span>{grp.label}</span>
                          <span className="section-count">
                            {grp.tasks.length}
                          </span>
                        </div>
                        {grp.tasks.map((task) => (
                          <TaskRow
                            key={task.id}
                            task={task}
                            lang={lang}
                            today={todayDate}
                            groupKey={grp.key}
                            draggable
                            isDragging={dragState?.task.id === task.id}
                            dropPosition={
                              dragState?.targetTaskId === task.id &&
                              dragState.task.id !== task.id
                                ? dragState.position
                                : null
                            }
                            onSelect={(tk) =>
                              setRoute({ kind: "edit", taskId: tk.id })
                            }
                            onToggleComplete={(tk) =>
                              void handleToggleComplete(tk)
                            }
                            onGripPointerDown={(e, tk) =>
                              startTaskDrag(e, "upcoming", grp.key, tk)
                            }
                          />
                        ))}
                      </div>
                    ))}
                    {upcomingGroups.length === 0 && (
                      <div className="empty-state">
                        <span>{searchQuery ? t.emptySearch : t.emptyList}</span>
                      </div>
                    )}
                  </>
                )}

                {tab === "all" && (
                  <>
                    {allGroups.map((grp) => (
                      <div key={grp.key} className="section-block">
                        <div className="section-header">
                          <span>{grp.label}</span>
                          <span className="section-count">
                            {grp.tasks.length}
                          </span>
                        </div>
                        {grp.tasks.map((task) => (
                          <TaskRow
                            key={task.id}
                            task={task}
                            lang={lang}
                            today={todayDate}
                            groupKey={grp.key}
                            draggable
                            isDragging={dragState?.task.id === task.id}
                            dropPosition={
                              dragState?.targetTaskId === task.id &&
                              dragState.task.id !== task.id
                                ? dragState.position
                                : null
                            }
                            onSelect={(tk) =>
                              setRoute({ kind: "edit", taskId: tk.id })
                            }
                            onToggleComplete={(tk) =>
                              void handleToggleComplete(tk)
                            }
                            onRescheduleTomorrow={(tk) =>
                              void handleRescheduleTomorrow(tk)
                            }
                            onGripPointerDown={(e, tk) =>
                              startTaskDrag(e, "all", grp.key, tk)
                            }
                          />
                        ))}
                      </div>
                    ))}
                    {allGroups.length === 0 && (
                      <div className="empty-state">
                        <span>{searchQuery ? t.emptySearch : t.emptyList}</span>
                      </div>
                    )}
                  </>
                )}
              </div>
            </main>

            {/* Bottom Frost Quick-Add Tile */}
            <QuickAdd
              lang={lang}
              value={quickDraft}
              onChange={setQuickDraft}
              onQuickSubmit={handleQuickAdd}
              onOpenDetails={() =>
                setRoute({ kind: "new", initialTitle: quickDraft })
              }
            />
          </>
        )}

        {dragState && (
          <div
            className="drag-ghost"
            style={{ left: dragState.x, top: dragState.y }}
          >
            {dragState.task.title}
          </div>
        )}

        {toast && (
          <div className="toast-bar">
            <span>{toast.text}</span>
            {toast.undo && (
              <button
                type="button"
                className="toast-undo"
                onClick={() => {
                  const fn = toast.undo!;
                  setToast(null);
                  void fn();
                }}
              >
                {t.undo}
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
