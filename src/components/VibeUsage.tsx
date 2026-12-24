import { useEffect, useState } from "react";
import { ArrowUpRight, Terminal, Triangle, X } from "lucide-react";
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
  if (!Number.isFinite(date.getTime())) return "—";
  const prefix = date.toDateString() === new Date().toDateString() ? "" : `${date.getMonth()+1}/${date.getDate()} `;
  return prefix + date.toTimeString().slice(0, 5);
}

function updatedAgo(timestamp: number, now: number, en: boolean) {
  if (!Number.isFinite(timestamp)) return en ? "Not checked" : "未查询";
  const seconds = Math.floor((now - timestamp) / 1000);
  if (seconds < 15) return en ? "Just now" : "刚刚";
  if (seconds < 60) return en ? `${seconds}s ago` : `${seconds} 秒前`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return en ? `${minutes}m ago` : `${minutes} 分钟前`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return en ? `${hours}h ago` : `${hours} 小时前`;
  const days = Math.floor(hours / 24);
  return en ? `${days}d ago` : `${days} 天前`;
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

// Use the same order and fallback in the rail and the flyout. Zero is a valid balance.
function quotaWindows({ settings, data }: Props) {
  const en = settings.language === "en";
  const weekly = { key: "weekly", short: en ? "W" : "周", label: en ? "Weekly left" : "每周剩余", metric: data?.quota?.weekly };
  const fiveHour = { key: "five_hour", short: "5h", label: en ? "5h left" : "5 小时剩余", metric: data?.quota?.five_hour };
  const ordered = settings.vibeWindow === "weekly" ? [weekly, fiveHour] : [fiveHour, weekly];
  return ordered.flatMap(({ metric, ...period }) => metric ? [{ ...period, ...metric }] : []);
}

export function VibeBadge(props: Props) {
  const { data } = props;
  const windows = quotaWindows(props);
  return <>
    <span className="vibe-sr">{data?.provider ? `VibeBar ${providerName(data.provider)}` : "VibeBar"}</span>
    <Logo id={data?.provider}/>
    {windows.length === 0 && <span className="vibe-percent missing">—</span>}
    {windows.map(({ key, short, label, remaining_percent: value }) => (
      <span key={key} className={`vibe-balance ${key}`}>
        <span className="vibe-sr">{label}</span>
        <span className="vibe-period" aria-hidden="true">{short}</span>
        <span className={`vibe-percent ${tone(value)}`}>{pct(value)}</span>
      </span>
    ))}
    {data?.quota && old(data.quota.fetched_at, 60) && <span className="vibe-stale-dot"/>}
  </>;
}

export function VibeCard({ settings, data, closing, close }: Props & { closing: boolean; close: () => void }) {
  const [error, setError] = useState(false);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    // The cache may stay unchanged while the card is open.
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const en = settings.language === "en";
  const id = data?.provider;
  const quota = data?.quota;
  const windows = quotaWindows({ settings, data });
  const usage = data?.usage;
  const staleQuota = !!quota && old(quota.fetched_at, 60);
  const staleTokens = !!usage && old(usage.updated_at, 5);
  // VibeBar's hover header tracks the active quota snapshot, independent of token scans.
  const fetchedAt = Date.parse(quota?.fetched_at ?? "");
  const updated = updatedAgo(fetchedAt, now, en);
  const freshness = !Number.isFinite(fetchedAt) ? "missing" : staleQuota ? "stale" : "fresh";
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
        <span className={`vibe-freshness ${freshness}`} tabIndex={0} aria-describedby="vibe-times">
          {updated}
          <span id="vibe-times" role="tooltip">
            <span>{en ? "Quota" : "额度"} {stamp(quota?.fetched_at)}</span>
            <span>Token {stamp(usage?.updated_at)}</span>
          </span>
        </span>
        <button type="button" onClick={close} aria-label={en ? "Close" : "收起"}><X size={15}/></button>
      </div>
      <div className="vibe-quotas">
        {windows.length === 0 && <span className="vibe-unavailable">{en ? "Quota unavailable" : "暂无额度数据"}</span>}
        {windows.map(({ key, label, remaining_percent: value, resets_in: reset }) => (
          <div key={key} className={`vibe-quota ${key} ${tone(value)}`}>
            <div><span>{label}</span><b>{pct(value)}</b></div>
            <div className="vibe-meter"><i style={{ width: pct(value) }}/></div>
            <small>{staleQuota ? (en ? "Older snapshot" : "额度快照较早")
              : reset ? (en ? `Resets in ${reset}` : `${reset.replace(/\s/g,"").replace(/d/g,"天").replace(/h/g,"小时").replace(/m/g,"分")}后重置`) : ""}</small>
          </div>
        ))}
      </div>
      <div className="vibe-stats">
        <div>{en ? "Today’s tokens" : "今日 Token"}<b>{usage ? tokens(usage.total_tokens, en) : "—"}</b></div>
        <div>{en ? "Turns" : "对话轮数"}<b>{usage?.turns.toLocaleString() ?? "—"}</b></div>
        <div>{en ? "Cache hit" : "缓存命中"}<b>{usage?.hit_percent == null ? "—" : usage.hit_percent.toFixed(1)+"%"}</b></div>
      </div>
      <div className="vibe-bottom">
        <small className={error || staleTokens || !data?.background ? "warn" : ""}>{status}</small>
        <button type="button" onClick={() => void api.openVibeBar().then(close).catch(() => setError(true))}>
          VibeBar <ArrowUpRight size={14}/>
        </button>
      </div>
    </div>
  );
}
