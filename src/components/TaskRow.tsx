import { useState } from "react";
import { Bell, Clock, Folder, GripVertical } from "lucide-react";
import { formatIsoToLocalTime } from "../api";
import { dict } from "../i18n";
import type { Language, Task } from "../types";
import { CheckCircle } from "./DialWidgets";

interface Props {
  task: Task;
  lang: Language;
  today: string;
  groupKey?: string;
  draggable?: boolean;
  isDragging?: boolean;
  dropPosition?: "before" | "after" | null;
  onSelect: (task: Task) => void;
  onToggleComplete: (task: Task) => void;
  onRescheduleTomorrow?: (task: Task) => void;
  onGripPointerDown?: (e: React.PointerEvent, task: Task) => void;
}

export function TaskRow({
  task,
  lang,
  today,
  groupKey,
  draggable = false,
  isDragging = false,
  dropPosition = null,
  onSelect,
  onToggleComplete,
  onRescheduleTomorrow,
  onGripPointerDown,
}: Props) {
  const t = dict(lang);
  const [completing, setCompleting] = useState(false);
  const isDone = task.status === "done";

  const timeBadge =
    formatIsoToLocalTime(task.scheduledAt) ?? formatIsoToLocalTime(task.dueAt);

  const isOverdue =
    !isDone &&
    ((task.dueDate !== null && task.dueDate < today) ||
      (task.dueAt !== null && new Date(task.dueAt).getTime() < Date.now()));

  const handleCheck = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (!isDone) {
      setCompleting(true);
      setTimeout(() => {
        setCompleting(false);
        onToggleComplete(task);
      }, 220);
    } else {
      onToggleComplete(task);
    }
  };

  return (
    <div
      className={`task-row ${isDone ? "done" : ""} ${completing ? "completing" : ""} ${isDragging ? "dragging" : ""} ${dropPosition === "before" ? "drop-before" : dropPosition === "after" ? "drop-after" : ""}`}
      data-task-id={!isDone && draggable ? task.id : undefined}
      data-group-key={!isDone && draggable ? groupKey : undefined}
      onClick={() => onSelect(task)}
    >
      {draggable && !isDone && (
        <span
          className="drag-grip"
          onClick={(e) => e.stopPropagation()}
          onPointerDown={(e) => {
            if (e.button !== 0) return;
            e.preventDefault();
            e.stopPropagation();
            onGripPointerDown?.(e, task);
          }}
        >
          <GripVertical size={13} />
        </span>
      )}

      <CheckCircle
        checked={isDone || completing}
        priority={task.priority}
        onClick={handleCheck}
        title={isDone ? t.reopen : t.complete}
      />

      <div className="task-main">
        <div className="task-title-line">
          <span className="task-title">{task.title}</span>
        </div>

        {(task.project ||
          task.estimateMinutes ||
          task.reminderAt ||
          task.dueDate ||
          (task.scheduledDate && task.scheduledDate !== today)) && (
          <div className="task-meta-line">
            {task.project && (
              <span className="meta-pill">
                <Folder size={10} />
                {task.project}
              </span>
            )}
            {task.estimateMinutes != null && (
              <span className="meta-pill">
                <Clock size={10} />
                {task.estimateMinutes}m
              </span>
            )}
            {task.reminderAt && !isDone && (
              <span className="meta-pill reminder">
                <Bell size={10} />
                {formatIsoToLocalTime(task.reminderAt)}
              </span>
            )}
            {task.dueDate && (
              <span className={`meta-pill ${isOverdue ? "overdue" : ""}`}>
                {task.dueDate}
              </span>
            )}
            {task.scheduledDate &&
              task.scheduledDate !== today &&
              task.scheduledDate !== task.dueDate && (
                <span className="meta-pill">{task.scheduledDate}</span>
              )}
          </div>
        )}
      </div>

      <div className="task-right">
        {timeBadge && <span className="task-time-badge">{timeBadge}</span>}
        {!isDone && onRescheduleTomorrow && (
          <div className="row-hover-actions">
            <button
              type="button"
              className="row-mini-btn"
              onClick={(e) => {
                e.stopPropagation();
                onRescheduleTomorrow(task);
              }}
            >
              {t.tomorrowShort}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
