import { useEffect, useState } from "react";
import { ArrowUpRight, Clock3, Terminal, Triangle, X } from "lucide-react";
import { api } from "../api";
import type { DesktopSettings, VibeSummary } from "../types";

export function useVibeUsage(enabled: boolean) {
  const [summary, setSummary] = useState<VibeSummary | null>(null);
  useEffect(() => {
    if (!enabled) {
      setSummary(null);
      return;
    }
    let disposed = false;
    let timer: number;
    let last = "";
    async function refresh() {
      const result = await api.getVibeUsage().catch(() => null);
      if (disposed) return;
      if (result && JSON.stringify(result) !== last) {
        last = JSON.stringify(result);
        setSummary(result);
        void api.updateFlyoutUsage(result);
      }
      timer = window.setTimeout(refresh, 2000);
    }
    void refresh();
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [enabled]);
  return summary;
}

type Props = { settings: DesktopSettings; data: VibeSummary | null };
type Provider = VibeSummary["provider"] | undefined;
const providerName = (p: Provider) => p === "codex" ? "Codex" : p === "antigravity" ? "Antigravity" : p || "VibeBar";
const pct = (value?: number) => value == null ? "—" : Math.round(value) + "%";
const tone = (value?: number) => value == null ? "missing" : value < 10 ? "low" : value < 20 ? "warning" : "";
const old = (stamp: string, minutes: number) => Date.now() - Date.parse(stamp) > minutes * 60000;

function stamp(value?: string) {
  if (!value) return "—";
  const date = new Date(value);
  const prefix = date.toDateString() === new Date().toDateString() ? "" : `${date.getMonth()+1}/${date.getDate()} `;
  return prefix + date.toTimeString().slice(0, 5);
}

function tokens(n: number, en: boolean) {
  if (en) return new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(n);
  if (n >= 1e8) return (n / 1e8).toFixed(2) + "亿";
  if (n >= 1e4) return Math.round(n / 1e4) + "万";
  return n.toLocaleString();
}

function Logo({ id }: { id: Provider }) {
  if (id !== "codex" && id !== "antigravity") return <span className="vibe-logo">V</span>;
  return <span className={`vibe-logo ${id}`}>{id === "codex" ? <Terminal size={14} strokeWidth={2.6}/> : <Triangle size={13} strokeWidth={2.6}/>}</span>;
}

export function VibeBadge({ settings, data }: Props) {
  const q = data?.quota;
  const value = q?.[settings.vibeWindow]?.remaining_percent;
  return <>
    <Logo id={data?.provider}/>
    <span className={`vibe-percent ${tone(value)}`}>{pct(value)}</span>
    {q && old(q.fetched_at, 60) && <span className="vibe-stale-dot"/>}
  </>;
}

export function VibeCard({ settings, data, closing, close }: Props & { closing: boolean; close: () => void }) {
  const [error, setError] = useState(false);
  const en = settings.language === "en";
  const id = data?.provider;
  const quota = data?.quota;
  const weekly = settings.vibeWindow === "weekly";
  const metric = quota?.[settings.vibeWindow];
  const value = metric?.remaining_percent;
  const usage = data?.usage;
  const staleQuota = !!quota && old(quota.fetched_at, 60);
  const staleTokens = !!usage && old(usage.updated_at, 5);
  const period = weekly ? (en ? "Weekly left" : "每周剩余") : (en ? "5h left" : "5 小时剩余");
  const reset = metric?.resets_in;
  const alternate = weekly ? quota?.five_hour : quota?.weekly;
  const alternateLabel = weekly ? (en ? "5 hours" : "5 小时") : (en ? "Weekly" : "每周");
  const status = error ? (en ? "Cannot open VibeBar" : "未找到 VibeBar 程序")
    : id && id !== "antigravity" && id !== "codex" ? (en ? "Unsupported provider" : "暂不支持此平台")
    : !data || (!quota && !usage) ? (en ? "Open VibeBar to sync" : "请打开 VibeBar 同步")
    : data.background === false ? (en ? "Enable Show Today's Tokens" : "请在 VibeBar 打开「显示今日 Token」")
    : !usage ? (en ? "Today’s data unavailable" : "暂无今日用量")
    : staleTokens ? (en ? "Last recorded usage" : "用量为上次快照")
    : (en ? "Synced from VibeBar" : "跟随 VibeBar 当前平台");
  return (
    <div className={`capsule-card vibe-card ${closing ? "closing" : ""}`} data-edge={settings.capsuleEdge}>
      <div className="vibe-heading">
        <Logo id={id}/><strong>{providerName(id)}</strong>
        {quota?.plan && <span className="vibe-plan">{quota.plan}</span>}
        <button type="button" onClick={close} aria-label={en ? "Close" : "收起"}><X size={15}/></button>
      </div>
      <div className={`vibe-main ${tone(value)}`}>
        <b>{pct(value)}</b><span>{period}</span>
        <small>{staleQuota ? (en ? "Older snapshot" : "额度快照较早")
          : !metric ? (en ? "Unavailable" : "暂未提供")
          : reset ? (en ? `Resets in ${reset}` : `${reset.replace(/d/g,"天").replace(/h/g,"小时").replace(/m/g,"分")}后重置`) : ""}</small>
      </div>
      <div className="vibe-meter"><i className={tone(value)} style={{width: pct(value ?? 0)}}/></div>
      <div className="vibe-rows">
        {alternate && <div className="vibe-row">
          <span>{alternateLabel}</span>
          <div className="vibe-meter"><i className={tone(alternate.remaining_percent)} style={{width: pct(alternate.remaining_percent)}}/></div>
          <b>{pct(alternate.remaining_percent)}</b>
        </div>}
      </div>
      <div className="vibe-stats">
        <div>{en ? "Today’s tokens" : "今日 Token"}<b>{usage ? tokens(usage.total_tokens, en) : "—"}</b></div>
        <div>{en ? "Turns" : "对话轮数"}<b>{usage?.turns.toLocaleString() ?? "—"}</b></div>
        <div>{en ? "Cache hit" : "缓存命中"}<b>{usage?.hit_percent == null ? "—" : usage.hit_percent.toFixed(1)+"%"}</b></div>
      </div>
      <div className="vibe-clock"><Clock3 size={12}/><span>{en ? "Quota" : "额度"} {stamp(quota?.fetched_at)}</span>
        <span>Token {stamp(usage?.updated_at)}</span></div>
      <div className="vibe-bottom">
        <small className={error || staleTokens || !data?.background ? "warn" : ""}>{status}</small>
        <button type="button" onClick={() => void api.openVibeBar().then(close).catch(() => setError(true))}>
          VibeBar <ArrowUpRight size={14}/>
        </button>
      </div>
    </div>
  );
}
