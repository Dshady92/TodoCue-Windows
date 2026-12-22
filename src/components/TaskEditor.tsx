import { useState } from "react";
import { Check, RotateCcw, Trash2 } from "lucide-react";
import {
  addDaysYmd,
  formatIsoToLocalDate,
  formatIsoToLocalDateTimeInput,
  formatIsoToLocalTime,
} from "../api";
import { dict } from "../i18n";
import type {
  CreateTaskInput,
  Language,
  Priority,
  Task,
  UpdateTaskInput,
} from "../types";

interface Props {
  lang: Language;
  today: string;
  projects: string[];
  task: Task | null; // null = create mode
  initialTitle?: string;
  onCancel: () => void;
  onCreate: (input: CreateTaskInput) => Promise<void>;
  onUpdate: (id: string, input: UpdateTaskInput) => Promise<void>;
  onToggleComplete?: (task: Task) => Promise<void>;
  onDelete?: (task: Task) => Promise<void>;
}

const PRIORITIES: Priority[] = ["none", "low", "medium", "high"];

export function TaskEditor({
  lang,
  today,
  projects,
  task,
  initialTitle = "",
  onCancel,
  onCreate,
  onUpdate,
  onToggleComplete,
  onDelete,
}: Props) {
  const t = dict(lang);

  const [title, setTitle] = useState(task?.title ?? initialTitle);
  const [notes, setNotes] = useState(task?.notes ?? "");
  const [project, setProject] = useState(task?.project ?? "");
  const [priority, setPriority] = useState<Priority>(task?.priority ?? "none");
  const [estimate, setEstimate] = useState(
    task?.estimateMinutes != null ? String(task.estimateMinutes) : "",
  );

  const [scheduledDate, setScheduledDate] = useState(
    task
      ? (task.scheduledDate ?? formatIsoToLocalDate(task.scheduledAt) ?? "")
      : today,
  );
  const [scheduledTime, setScheduledTime] = useState(
    task ? (formatIsoToLocalTime(task.scheduledAt) ?? "") : "",
  );

  const [dueDate, setDueDate] = useState(
    task ? (task.dueDate ?? formatIsoToLocalDate(task.dueAt) ?? "") : "",
  );
  const [dueTime, setDueTime] = useState(
    task ? (formatIsoToLocalTime(task.dueAt) ?? "") : "",
  );

  const [reminderAt, setReminderAt] = useState(
    task ? formatIsoToLocalDateTimeInput(task.reminderAt) : "",
  );

  const [confirmDel, setConfirmDel] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const tomorrow = addDaysYmd(today, 1);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanTitle = title.trim();
    if (!cleanTitle) {
      setError(lang === "en" ? "Title is required" : "请输入任务标题");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const estNum =
        estimate.trim() === "" ? null : Math.max(0, parseInt(estimate, 10) || 0);

      const schedDateVal =
        scheduledDate && !scheduledTime ? scheduledDate : null;
      const schedAtVal =
        scheduledDate && scheduledTime
          ? `${scheduledDate}T${scheduledTime}:00`
          : null;

      const dueDateVal = dueDate && !dueTime ? dueDate : null;
      const dueAtVal =
        dueDate && dueTime ? `${dueDate}T${dueTime}:00` : null;

      const remVal = reminderAt ? `${reminderAt}:00` : null;

      if (!task) {
        await onCreate({
          title: cleanTitle,
          notes: notes.trim() || null,
          project: project.trim() || null,
          priority,
          estimateMinutes: estNum,
          scheduledDate: schedDateVal,
          scheduledAt: schedAtVal,
          dueDate: dueDateVal,
          dueAt: dueAtVal,
          reminderAt: remVal,
        });
      } else {
        await onUpdate(task.id, {
          expectedVersion: task.version,
          title: cleanTitle,
          notes: notes.trim() || null,
          project: project.trim() || null,
          priority,
          estimateMinutes: estNum,
          scheduledDate: schedDateVal,
          scheduledAt: schedAtVal,
          dueDate: dueDateVal,
          dueAt: dueAtVal,
          reminderAt: remVal,
        });
      }
      onCancel();
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const priorityLabel = (p: Priority) =>
    p === "none"
      ? t.priorityNone
      : p === "low"
        ? t.priorityLow
        : p === "medium"
          ? t.priorityMedium
          : t.priorityHigh;

  return (
    <form className="tile frost subpage-tile" onSubmit={handleSave}>
      <div className="subpage-scroll">
        {error && (
          <div style={{ color: "var(--danger)", fontSize: 12 }}>{error}</div>
        )}

        <div className="field-group">
          <label className="field-label">{t.titleLabel}</label>
          <input
            className="field-input"
            autoFocus
            value={title}
            placeholder={t.titlePlaceholder}
            onChange={(e) => setTitle(e.target.value)}
          />
        </div>

        <div className="field-group">
          <label className="field-label">{t.notesLabel}</label>
          <textarea
            className="field-textarea"
            value={notes}
            placeholder={t.notesPlaceholder}
            onChange={(e) => setNotes(e.target.value)}
          />
        </div>

        <div className="form-grid-2">
          <div className="field-group">
            <label className="field-label">{t.projectLabel}</label>
            <input
              className="field-input"
              list="todocue-projects"
              value={project}
              placeholder={t.projectPlaceholder}
              onChange={(e) => setProject(e.target.value)}
            />
            <datalist id="todocue-projects">
              {projects.map((p) => (
                <option key={p} value={p} />
              ))}
            </datalist>
          </div>

          <div className="field-group">
            <label className="field-label">{t.estimateLabel}</label>
            <input
              className="field-input"
              type="number"
              min={0}
              max={1440}
              value={estimate}
              placeholder="25"
              onChange={(e) => setEstimate(e.target.value)}
            />
          </div>
        </div>

        <div className="field-group">
          <label className="field-label">{t.priorityLabel}</label>
          <div className="chip-row">
            {PRIORITIES.map((p) => (
              <button
                key={p}
                type="button"
                className={`seg-btn ${priority === p ? "active" : ""}`}
                onClick={() => setPriority(p)}
              >
                {priorityLabel(p)}
              </button>
            ))}
          </div>
        </div>

        <div className="field-group">
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <label className="field-label">{t.scheduleLabel}</label>
            <div className="chip-row">
              <button
                type="button"
                className="seg-btn"
                onClick={() => setScheduledDate(today)}
              >
                {t.todayBtn}
              </button>
              <button
                type="button"
                className="seg-btn"
                onClick={() => setScheduledDate(tomorrow)}
              >
                {t.tomorrowBtn}
              </button>
              <button
                type="button"
                className="seg-btn"
                onClick={() => {
                  setScheduledDate("");
                  setScheduledTime("");
                }}
              >
                {t.clearBtn}
              </button>
            </div>
          </div>
          <div className="form-grid-2">
            <input
              className="field-input"
              type="date"
              value={scheduledDate}
              onChange={(e) => setScheduledDate(e.target.value)}
            />
            <input
              className="field-input"
              type="time"
              value={scheduledTime}
              onChange={(e) => setScheduledTime(e.target.value)}
            />
          </div>
        </div>

        <div className="field-group">
          <label className="field-label">{t.dueLabel}</label>
          <div className="form-grid-2">
            <input
              className="field-input"
              type="date"
              value={dueDate}
              onChange={(e) => setDueDate(e.target.value)}
            />
            <input
              className="field-input"
              type="time"
              value={dueTime}
              onChange={(e) => setDueTime(e.target.value)}
            />
          </div>
        </div>

        <div className="field-group">
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <label className="field-label">{t.reminderLabel}</label>
            {reminderAt && (
              <button
                type="button"
                className="seg-btn"
                onClick={() => setReminderAt("")}
              >
                {t.clearBtn}
              </button>
            )}
          </div>
          <input
            className="field-input"
            type="datetime-local"
            value={reminderAt}
            onChange={(e) => setReminderAt(e.target.value)}
          />
        </div>
      </div>

      <div className="subpage-footer">
        <div className="footer-group">
          {task && onToggleComplete && (
            <button
              type="button"
              className="btn-secondary"
              title={task.status === "done" ? t.reopen : t.complete}
              onClick={async () => {
                await onToggleComplete(task);
                onCancel();
              }}
            >
              {task.status === "done" ? (
                <RotateCcw size={13} />
              ) : (
                <Check size={13} />
              )}
              <span>
                {task.status === "done"
                  ? lang === "en"
                    ? "Reopen"
                    : "重开"
                  : lang === "en"
                    ? "Done"
                    : "完成"}
              </span>
            </button>
          )}
          {task && onDelete && (
            <button
              type="button"
              className={`btn-danger ${confirmDel ? "" : "icon-only"}`}
              title={confirmDel ? t.confirmDelete : t.delete}
              onClick={async () => {
                if (!confirmDel) {
                  setConfirmDel(true);
                  return;
                }
                await onDelete(task);
                onCancel();
              }}
            >
              <Trash2 size={13} />
              {confirmDel && (
                <span>{lang === "en" ? "Confirm" : "确认删除"}</span>
              )}
            </button>
          )}
        </div>

        <div className="footer-group">
          <button type="button" className="btn-secondary" onClick={onCancel}>
            {t.cancel}
          </button>
          <button type="submit" className="btn-primary" disabled={saving}>
            {task ? t.save : t.create}
          </button>
        </div>
      </div>
    </form>
  );
}
