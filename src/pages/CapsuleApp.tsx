import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import {
  ArrowUp,
  ArrowUpRight,
  Bell,
  Check,
  ChevronRight,
  CornerDownRight,
  Pin,
  Plus,
} from "lucide-react";
import {
  addDaysYmd,
  api,
  defaultSettings,
  formatIsoToLocalDate,
  localTodayYmd,
} from "../api";
import { CheckCircle, CueMark } from "../components/DialWidgets";
import { useVibeUsage, VibeBadge, VibeCard } from "../components/VibeUsage";
import "../styles/vibe.css";
import type {
  BoardResult,
  DesktopSettings,
  Language,
  ReminderCue,
  Task,
  VibeSummary,
} from "../types";

const ZH_WEEKDAYS = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
const EN_WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const EN_MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

function parseLocalYmd(ymd: string): Date {
  const [y, m, d] = ymd.split("-").map(Number);
  return new Date(y, m - 1, d);
}

function formatFullDay(ymd: string, lang: Language): string {
  const dt = parseLocalYmd(ymd);
  if (lang === "en") {
    return `${EN_WEEKDAYS[dt.getDay()]}, ${EN_MONTHS[dt.getMonth()]} ${dt.getDate()}`;
  }
  return `${dt.getMonth() + 1}月${dt.getDate()}日${ZH_WEEKDAYS[dt.getDay()]}`;
}

function formatFriendlyDate(
  ymd: string | null,
  today: string,
  lang: Language,
): string {
  if (!ymd) return lang === "en" ? "Today" : "今天";
  if (ymd === today) return lang === "en" ? "Today" : "今天";
  if (ymd === addDaysYmd(today, -1)) return lang === "en" ? "Yesterday" : "昨天";
  if (ymd === addDaysYmd(today, 1)) return lang === "en" ? "Tomorrow" : "明天";
  return formatFullDay(ymd, lang);
}

function MiniProgressRing({
  completed,
  total,
}: {
  completed: number;
  total: number;
}) {
  const r = 6.5;
  const c = 2 * Math.PI * r;
  const ratio = total > 0 ? Math.min(1, completed / total) : 0;
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <circle
        cx="8"
        cy="8"
        r={r}
        fill="none"
        stroke="rgba(255,255,255,0.22)"
        strokeWidth="1.6"
      />
      {ratio > 0 && (
        <circle
          cx="8"
          cy="8"
          r={r}
          fill="none"
          stroke="#F26A2E"
          strokeWidth="1.8"
          strokeLinecap="round"
          strokeDasharray={`${c * ratio} ${c}`}
          transform="rotate(-90 8 8)"
        />
      )}
    </svg>
  );
}

function useCapsuleData() {
  const [board, setBoard] = useState<BoardResult | null>(null);
  const [settings, setSettings] = useState<DesktopSettings>(defaultSettings);
  const refreshBoard = useCallback(async () => {
    try {
      setBoard(await api.getBoard());
    } catch {
      // The next runtime event retries.
    }
  }, []);
  useEffect(() => {
    void api.getSettings().then(setSettings);
    void refreshBoard();
    const listeners = [
      api.onRuntimeEvent(() => void refreshBoard()),
      api.onSettingsChanged(setSettings),
    ];
    return () => listeners.forEach(listener => void listener.then(unlisten => unlisten()));
  }, [refreshBoard]);
  return { board, settings, refreshBoard };
}

// The rail never moves or resizes when a card opens, even at a monitor corner.
export function CapsuleApp() {
  const { board, settings } = useCapsuleData();
  const remaining = board?.today.remaining ?? 0;
  const lang = settings.language;
  const vertical = settings.capsuleEdge !== "top";
  const integrated = settings.vibeEnabled && settings.capsuleEnabled;
  const summary = useVibeUsage(integrated);
  const dragOrigin = useRef<{ x: number; y: number } | null>(null);
  const lastDragAt = useRef(0);
  const clicked = useRef<boolean | null>(null);
  const hoverTimer = useRef<number | null>(null);
  const latest = useRef(summary);
  useEffect(() => { latest.current = summary; }, [summary]);
  useEffect(() => () => {
    if (hoverTimer.current) window.clearTimeout(hoverTimer.current);
  }, []);

  const open = (usage: boolean, click: boolean) => {
    if (click) clicked.current = usage;
    void api.openFlyout({ usage, click, summary: latest.current });
  };
  const hover = (usage: boolean) => {
    if (hoverTimer.current) window.clearTimeout(hoverTimer.current);
    // Releasing pointer capture may synthesize another enter on the clicked button.
    if (dragOrigin.current || clicked.current === usage) return;
    clicked.current = null;
    hoverTimer.current = window.setTimeout(() => {
      if (!dragOrigin.current) open(usage, false);
    }, 200);
  };

  return (
    <div className={`capsule-root ${integrated ? "integrated" : ""}`} data-dock={settings.capsuleEdge}>
      <div
        className={`capsule-pill ${vertical ? "vertical" : ""}`}
        onMouseLeave={() => {
          clicked.current = null;
          if (hoverTimer.current) window.clearTimeout(hoverTimer.current);
        }}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          if (hoverTimer.current) {
            window.clearTimeout(hoverTimer.current);
            hoverTimer.current = null;
          }
          try {
            e.currentTarget.setPointerCapture(e.pointerId);
          } catch {
            // ignore
          }
          dragOrigin.current = { x: e.screenX, y: e.screenY };
        }}
        onPointerMove={(e) => {
          const origin = dragOrigin.current;
          if (!origin || (e.buttons & 1) === 0) return;
          const dx = e.screenX - origin.x;
          const dy = e.screenY - origin.y;
          if (Math.hypot(dx, dy) >= 3) {
            dragOrigin.current = null;
            lastDragAt.current = Date.now();
            try {
              e.currentTarget.releasePointerCapture(e.pointerId);
            } catch {
              // ignore
            }
            void api.startCapsuleDrag();
          }
        }}
        onPointerUp={(e) => {
          try {
            if (e.currentTarget.hasPointerCapture(e.pointerId)) {
              e.currentTarget.releasePointerCapture(e.pointerId);
            }
          } catch {
            // ignore
          }
          const origin = dragOrigin.current;
          dragOrigin.current = null;
          if (!origin || Date.now() - lastDragAt.current < 300) return;
          const usage = integrated && !!document.elementFromPoint(e.clientX, e.clientY)?.closest(".vibe-trigger");
          open(usage, true);
        }}
        onPointerCancel={() => {
          dragOrigin.current = null;
        }}
      >
        <button type="button" className="cue-trigger"
          onMouseEnter={() => hover(false)}
          onClick={e => { if (!e.detail) open(false, true); }}
          aria-label={
          lang === "en"
            ? `TodoCue · ${remaining} left (drag to move / click to open)`
            : `TodoCue · 还剩 ${remaining} 件（按住拖动可换边/任意位置，单击展开）`
        }
        >
          <CueMark size={vertical ? 20 : 18} />
          <span className={`capsule-count ${remaining === 0 ? "zero" : ""}`}>
            {remaining > 99 ? "99+" : remaining}
          </span>
        </button>
        {integrated && <button type="button"
          className="vibe-trigger"
          onMouseEnter={() => hover(true)}
          onClick={e => { if (!e.detail) open(true, true); }}>
          <VibeBadge settings={settings} data={summary}/>
        </button>}
      </div>
    </div>
  );
}

export function CapsuleFlyout() {
  const { board, settings, refreshBoard } = useCapsuleData();
  const [expanded, setExpanded] = useState(false);
  const [usageView, setUsageView] = useState(false);
  const [closing, setClosing] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [quick, setQuick] = useState("");
  const [cues, setCues] = useState<ReminderCue[]>([]);
  const [feedback, setFeedback] = useState<string | null>(null);

  const closeAnimTimer = useRef<number | null>(null);
  const feedbackTimer = useRef<number | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const lang = settings.language;
  const integrated = settings.vibeEnabled && settings.capsuleEnabled;
  const usageOpen = integrated && usageView && expanded && cues.length === 0;
  const [summary, setSummary] = useState<VibeSummary | null>(null);

  const showFeedback = useCallback((msg: string) => {
    if (feedbackTimer.current) window.clearTimeout(feedbackTimer.current);
    setFeedback(msg);
    feedbackTimer.current = window.setTimeout(() => setFeedback(null), 2200);
  }, []);

  const openCapsule = useCallback((shouldPin = false, usage = false) => {
    if (closeAnimTimer.current) {
      window.clearTimeout(closeAnimTimer.current);
      closeAnimTimer.current = null;
    }
    setClosing(false);
    setUsageView(usage);
    setExpanded(true);
    if (shouldPin) {
      setPinned(true);
    }
  }, []);

  const collapseCapsule = useCallback((clearCues = false) => {
    if (clearCues) setCues([]);
    if (closeAnimTimer.current) return;
    setClosing(true);
    closeAnimTimer.current = window.setTimeout(() => {
      closeAnimTimer.current = null;
      setClosing(false);
      setPinned(false);
      setExpanded(false);
      setUsageView(false);
    }, 165);
  }, []);

  const handleOpen = useEffectEvent(({ usage, click, summary }: Parameters<typeof api.openFlyout>[0]) => {
    if (!click && pinned) return;
    if (usage && cues.length) return;
    if (usage) {
      setSummary(summary);
      setPinned(false);
    } else {
      void refreshBoard();
    }
    openCapsule(click && !usage, usage);
    if (click && !usage) setTimeout(() => inputRef.current?.focus(), 100);
  });

  useEffect(() => {
    const listeners = [
      api.onOpenFlyout(request => handleOpen(request)),
      api.onFlyoutUsage(setSummary),
      api.onCapsuleOutside(() => collapseCapsule(false)),
      api.onReminderCue((cue) => {
        setCues((prev) => [
          cue,
          ...prev.filter((c) => c.reminderId !== cue.reminderId),
        ]);
        openCapsule(false);
      }),
    ];

    return () => {
      listeners.forEach(listener => void listener.then(unlisten => unlisten()));
      for (const ref of [closeAnimTimer, feedbackTimer]) {
        if (ref.current) window.clearTimeout(ref.current);
      }
    };
  }, [collapseCapsule, openCapsule]);

  // Collapse on Esc
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        collapseCapsule(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [collapseCapsule]);

  const todayDate = localTodayYmd(board?.context.timezone);
  const remaining = board?.today.remaining ?? 0;
  const doneToday = board?.today.completed.length ?? 0;
  const totalToday = remaining + doneToday;

  const nextCandidate = board?.next.next ?? null;
  const nextTask = nextCandidate?.task ?? null;

  // Remaining today items excluding the hero NEXT task
  const listSections = useMemo(() => {
    if (!board) return [];
    const rest = board.today.items.filter(
      (item) => !nextTask || item.task.id !== nextTask.id,
    );
    const overdue = rest.filter((i) => i.section === "overdue");
    const must = rest.filter((i) => i.section === "must");
    const scheduled = rest.filter((i) => i.section === "scheduled");
    return [
      {
        key: "overdue",
        label: lang === "en" ? "Overdue" : "已逾期",
        tone: "overdue",
        items: overdue,
      },
      {
        key: "must",
        label: lang === "en" ? "Due Today" : "今日截止",
        tone: "must",
        items: must,
      },
      {
        key: "scheduled",
        label: lang === "en" ? "Scheduled" : "已安排",
        tone: "",
        items: scheduled,
      },
    ].filter((s) => s.items.length > 0);
  }, [board, lang, nextTask]);

  const restCount = listSections.reduce((acc, s) => acc + s.items.length, 0);

  // Resize & position native Windows capsule smoothly without stealing focus unless pinned
  useEffect(() => {
    const width = usageOpen ? 374 : 548;
    const listHeight =
      restCount > 0 ? Math.min(220, listSections.length * 28 + restCount * 54) : 0;
    const heroHeight = nextTask ? 162 : 94;
    const cueHeight = cues.length > 0 ? cues.length * 120 : 0;
    const height = usageOpen ? 286 : Math.min(620, 178 + heroHeight + listHeight + cueHeight);
    void api.presentCapsule({
      expanded,
      autoHide: !pinned && cues.length === 0,
      interactive: pinned,
      width,
      height,
    });
  }, [
    cues.length,
    expanded,
    usageOpen,
    integrated,
    settings.capsuleEnabled,
    listSections.length,
    !!nextTask,
    pinned,
    restCount,
    settings.capsuleAnchor,
    settings.capsuleEdge,
  ]);

  const isOpen = expanded;
  const topAlign =
    (settings.capsuleAnchor ?? 0.5) < 0.14
      ? "start"
      : (settings.capsuleAnchor ?? 0.5) > 0.86
        ? "end"
        : "center";

  const completeTask = async (task: Task) => {
    await api.completeTask(task.id, task.version);
    setCues((prev) => prev.filter((c) => c.taskId !== task.id));
    await refreshBoard();
  };

  const dismissCue = async (cue: ReminderCue) => {
    try {
      // Clear reminder so it won't remind again, while keeping the task unfinished (status: todo)
      await api.updateTask(cue.taskId, { reminderAt: null });
    } catch {
      // ignore if task was already removed/modified
    }
    const remainingCues = cues.filter((c) => c.reminderId !== cue.reminderId);
    setCues(remainingCues);
    await refreshBoard();
    if (remainingCues.length === 0 && !pinned) {
      collapseCapsule(true);
    }
  };

  const snooze10m = async (task: Task) => {
    const updated = await api.snoozeTask(task.id, 10, task.version);
    setCues((prev) => prev.filter((c) => c.taskId !== task.id));
    const at = updated.reminderAt
      ? new Date(updated.reminderAt).toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
          hour12: false,
        })
      : "";
    showFeedback(
      lang === "en"
        ? `Reminder set for ${at} (+10m)`
        : `已设为 ${at} 提醒（10 分钟后）`,
    );
    await refreshBoard();
  };

  const rescheduleTomorrow = async (task: Task) => {
    const today = localTodayYmd(board?.context.timezone);
    await api.updateTask(task.id, {
      expectedVersion: task.version,
      scheduledDate: addDaysYmd(today, 1),
      scheduledAt: null,
    });
    showFeedback(lang === "en" ? "Moved to tomorrow" : "已改期到明天");
    await refreshBoard();
  };

  const submitQuick = async (e: React.FormEvent) => {
    e.preventDefault();
    const title = quick.trim();
    if (!title) return;
    const today = localTodayYmd(board?.context.timezone);
    await api.createTask({ title, scheduledDate: today });
    setQuick("");
    await refreshBoard();
  };

  const taskDateSub = (task: Task) => {
    const d =
      task.scheduledDate ??
      formatIsoToLocalDate(task.scheduledAt) ??
      task.dueDate ??
      formatIsoToLocalDate(task.dueAt);
    const dateLabel = formatFriendlyDate(d, todayDate, lang);
    return task.project ? `${dateLabel} · ${task.project}` : dateLabel;
  };

  const reasonText = (group?: string, fallback?: string) => {
    if (lang === "en") {
      if (group === "overdue") return "Overdue";
      if (group === "due_today") return "Due today";
      if (group === "scheduled_reached") return "Scheduled time reached";
      return "Ready to start";
    }
    if (group === "scheduled_reached") return "已到计划时间";
    return fallback ?? "已到计划时间";
  };

  return (
    <div className="capsule-root expanded" data-dock={settings.capsuleEdge}>
      {isOpen && (usageOpen ? (
        <VibeCard settings={settings} data={summary} closing={closing} close={() => collapseCapsule(false)}/>
      ) : (
        <div
          className={`capsule-card ${closing ? "closing" : ""}`}
          data-edge={settings.capsuleEdge}
          data-align={topAlign}
        >
          {/* 1. Header Row (drag to move/re-dock) */}
          <div
            className="cap-header"
            onMouseDown={(e) => {
              if (e.button !== 0) return;
              const target = e.target as HTMLElement | null;
              if (target?.closest("button")) return;
              e.preventDefault();
              void api.startCapsuleDrag();
            }}
          >
            <div className="cap-head-left">
              <CueMark size={26} />
              <div className="cap-head-titles">
                <span className="cap-head-day">
                  {lang === "en" ? "Today" : "今天"}
                </span>
                <span className="cap-head-date">
                  {formatFullDay(todayDate, lang)}
                </span>
              </div>
            </div>

            <div className="cap-head-right">
              <span className="cap-remaining-pill">
                <MiniProgressRing completed={doneToday} total={totalToday} />
                <span>
                  {lang === "en"
                    ? `${remaining} left`
                    : `还剩 ${remaining} 件`}
                </span>
              </span>
              <button
                type="button"
                className="cap-icon-btn"
                title={lang === "en" ? "New task" : "新建任务"}
                onClick={() => {
                  collapseCapsule(false);
                  void api.showPanel(true, "new_task");
                }}
              >
                <Plus size={15} />
              </button>
              <button
                type="button"
                className={`cap-icon-btn ${pinned ? "active" : ""}`}
                title={lang === "en" ? "Pin open" : "固定展开"}
                onClick={() => setPinned((v) => !v)}
              >
                <Pin size={14} />
              </button>
            </div>
          </div>

          {/* Reminder Cue Banner if a reminder just fired */}
          {cues.map((cue) => (
            <div key={cue.reminderId} className="capsule-reminder-banner">
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: 6,
                  fontSize: 11,
                  color: "#ff9a6c",
                  fontWeight: 600,
                }}
              >
                <Bell size={12} />
                <span>{lang === "en" ? "Reminder" : "到点提醒"}</span>
              </div>
              <div style={{ fontSize: 14, fontWeight: 700 }}>{cue.title}</div>
              <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                <button
                  type="button"
                  className="row-mini-btn"
                  style={{
                    background: "#f26a2e",
                    color: "#fff",
                    height: 26,
                    padding: "0 12px",
                    fontSize: 11,
                    fontWeight: 600,
                  }}
                  onClick={async () => {
                    await api.completeTask(cue.taskId);
                    const rest = cues.filter(
                      (c) => c.reminderId !== cue.reminderId,
                    );
                    setCues(rest);
                    await refreshBoard();
                    if (rest.length === 0 && !pinned) {
                      collapseCapsule(true);
                    }
                  }}
                >
                  {lang === "en" ? "Complete" : "完成"}
                </button>
                <button
                  type="button"
                  className="row-mini-btn"
                  style={{ height: 26, padding: "0 12px", fontSize: 11 }}
                  onClick={async () => {
                    await api.snoozeTask(cue.taskId, 10);
                    const rest = cues.filter(
                      (c) => c.reminderId !== cue.reminderId,
                    );
                    setCues(rest);
                    await refreshBoard();
                    if (rest.length === 0 && !pinned) {
                      collapseCapsule(true);
                    }
                  }}
                >
                  {lang === "en" ? "Snooze 10m" : "10 分钟后提醒"}
                </button>
                <button
                  type="button"
                  className="row-mini-btn"
                  style={{
                    height: 26,
                    padding: "0 12px",
                    fontSize: 11,
                    background: "rgba(255, 255, 255, 0.06)",
                    color: "#c5c9d1",
                    marginLeft: "auto",
                  }}
                  onClick={() => void dismissCue(cue)}
                >
                  {lang === "en" ? "Dismiss" : "忽略"}
                </button>
              </div>
            </div>
          ))}

          {/* 2. NEXT Hero Card (matching original TodoCue Notch Quick Look) */}
          <div className="cap-next-card">
            <div className="cap-next-top">
              <span className="cap-next-eyebrow">
                <strong>NEXT</strong>
                <span>{lang === "en" ? "Up next" : "下一步"}</span>
              </span>
              {nextCandidate && (
                <span className="cap-next-reason">
                  {reasonText(nextCandidate.group, nextCandidate.reason)}
                </span>
              )}
            </div>

            {nextTask ? (
              <>
                <div
                  className="cap-next-title"
                  onClick={() => {
                    collapseCapsule(false);
                    void api.showPanel(true, `task:${nextTask.id}`);
                  }}
                >
                  {nextTask.title}
                </div>
                <div className="cap-next-sub">{taskDateSub(nextTask)}</div>

                <div className="cap-next-actions">
                  <button
                    type="button"
                    className="cap-pill-primary"
                    onClick={() => void completeTask(nextTask)}
                  >
                    <span className="cap-pill-primary-disc">
                      <Check size={13} strokeWidth={2.8} />
                    </span>
                    {lang === "en" ? "Complete" : "完成"}
                  </button>

                  <button
                    type="button"
                    className="cap-pill-ghost"
                    onClick={() => void snooze10m(nextTask)}
                  >
                    <span className="cap-pill-ghost-disc">
                      <span
                        style={{
                          fontSize: 9,
                          fontWeight: 700,
                          letterSpacing: "-0.04em",
                        }}
                      >
                        Zz
                      </span>
                    </span>
                    {lang === "en" ? "Remind in 10m" : "10 分钟后提醒"}
                  </button>

                  <button
                    type="button"
                    className="cap-pill-ghost"
                    onClick={() => void rescheduleTomorrow(nextTask)}
                  >
                    <span className="cap-pill-ghost-disc">
                      <CornerDownRight size={12} />
                    </span>
                    {lang === "en" ? "Tomorrow" : "明天"}
                  </button>

                  <button
                    type="button"
                    className="cap-next-chevron"
                    title={lang === "en" ? "Open details" : "查看详情"}
                    onClick={() => {
                      collapseCapsule(false);
                      void api.showPanel(true, `task:${nextTask.id}`);
                    }}
                  >
                    <ChevronRight size={15} />
                  </button>
                </div>
              </>
            ) : (
              <>
                <div className="cap-next-title" style={{ cursor: "default" }}>
                  {lang === "en" ? "All clear for today" : "今天已清空"}
                </div>
                <div className="cap-next-sub">
                  {lang === "en"
                    ? "Take a breather, or add a task below."
                    : "喘口气，或在下方顺手记下新的安排。"}
                </div>
              </>
            )}
          </div>

          {feedback && <div className="cap-feedback">{feedback}</div>}

          {/* 3. Remaining Scheduled / Overdue / Must List */}
          {listSections.length > 0 && (
            <div className="capsule-card-list">
              {listSections.map((sec) => (
                <div key={sec.key}>
                  <div className={`cap-section-title ${sec.tone}`}>
                    <span>{sec.label}</span>
                    <span>{sec.items.length}</span>
                  </div>
                  {sec.items.map(({ task }) => (
                    <div
                      key={task.id}
                      className="cap-row"
                      onClick={() => {
                        collapseCapsule(false);
                        void api.showPanel(true, `task:${task.id}`);
                      }}
                    >
                      <CheckCircle
                        checked={false}
                        priority={task.priority}
                        onClick={(e) => {
                          e.stopPropagation();
                          void completeTask(task);
                        }}
                        title={lang === "en" ? "Complete" : "完成"}
                      />
                      <div className="cap-row-main">
                        <span className="cap-row-title">{task.title}</span>
                        <span className="cap-row-sub">{taskDateSub(task)}</span>
                      </div>
                      <div className="cap-row-actions">
                        <button
                          type="button"
                          className="row-mini-btn"
                          onClick={(e) => {
                            e.stopPropagation();
                            void snooze10m(task);
                          }}
                        >
                          {lang === "en" ? "+10m" : "10m后"}
                        </button>
                        <button
                          type="button"
                          className="row-mini-btn"
                          onClick={(e) => {
                            e.stopPropagation();
                            void rescheduleTomorrow(task);
                          }}
                        >
                          {lang === "en" ? "Tmrw" : "明天"}
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              ))}
            </div>
          )}

          {/* 4. Bottom Quick-Add + View All Footer */}
          <div className="cap-footer">
            <form
              className="cap-quick-input-wrap"
              onSubmit={submitQuick}
              onMouseDown={() => setPinned(true)}
            >
              <button
                type="submit"
                className={`cap-quick-disc ${quick.trim() ? "active" : ""}`}
                onClick={(e) => {
                  if (!quick.trim()) {
                    e.preventDefault();
                    setPinned(true);
                    inputRef.current?.focus();
                  }
                }}
              >
                {quick.trim() ? <ArrowUp size={13} /> : <Plus size={14} />}
              </button>
              <input
                ref={inputRef}
                value={quick}
                placeholder={
                  lang === "en"
                    ? "Add to today, press Enter"
                    : "添加到今天，回车创建"
                }
                onFocus={() => setPinned(true)}
                onChange={(e) => setQuick(e.target.value)}
              />
            </form>

            <button
              type="button"
              className="cap-view-all-btn"
              onClick={() => {
                collapseCapsule(false);
                void api.showPanel(true);
              }}
            >
              <span className="cap-pill-ghost-disc">
                <ArrowUpRight size={13} />
              </span>
              {lang === "en" ? "View all" : "查看全部"}
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}
