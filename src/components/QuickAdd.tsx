import { useRef, useState } from "react";
import { ArrowUp, Plus } from "lucide-react";
import { dict } from "../i18n";
import type { Language } from "../types";

interface Props {
  lang: Language;
  value: string;
  onChange: (val: string) => void;
  onQuickSubmit: (title: string) => Promise<void>;
  onOpenDetails: () => void;
}

export function QuickAdd({
  lang,
  value,
  onChange,
  onQuickSubmit,
  onOpenDetails,
}: Props) {
  const t = dict(lang);
  const [focused, setFocused] = useState(false);
  const [busy, setBusy] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const hasText = value.trim().length > 0;

  const submit = async () => {
    const trimmed = value.trim();
    if (!trimmed || busy) return;
    setBusy(true);
    try {
      await onQuickSubmit(trimmed);
      onChange("");
    } catch {
      // keep draft so user can retry; parent shows error toast
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="tile frost quick-add-tile">
      <button
        type="button"
        className={`quick-add-disc ${focused || hasText ? "active" : ""}`}
        onClick={() => {
          if (hasText) {
            void submit();
          } else {
            inputRef.current?.focus();
          }
        }}
        disabled={busy}
        title={hasText ? t.create : t.newTask}
      >
        {hasText ? <ArrowUp size={15} /> : <Plus size={15} />}
      </button>

      <input
        ref={inputRef}
        className="quick-add-input"
        value={value}
        placeholder={t.quickPlaceholder}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.nativeEvent.isComposing) {
            e.preventDefault();
            void submit();
          }
        }}
      />

      <button
        type="button"
        className="quick-details-btn"
        onClick={onOpenDetails}
      >
        {t.addDetails}
      </button>
    </div>
  );
}
