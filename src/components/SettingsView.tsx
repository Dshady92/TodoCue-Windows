import { useEffect, useState } from "react";
import { api } from "../api";
import { dict } from "../i18n";
import type {
  ConnectionBundle,
  DesktopSettings,
  DockEdge,
  Language,
  ThemeMode,
} from "../types";

interface Props {
  settings: DesktopSettings;
  onSave: (next: DesktopSettings) => Promise<void>;
  onClose: () => void;
}

function Switch({
  checked,
  onChange,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      className={`toggle ${checked ? "on" : ""}`}
      onClick={() => onChange(!checked)}
    >
      <span className="toggle-thumb" />
    </button>
  );
}

export function SettingsView({ settings, onSave, onClose }: Props) {
  const t = dict(settings.language);
  const [connInfo, setConnInfo] = useState<ConnectionBundle | null>(null);
  const [shortcutDraft, setShortcutDraft] = useState(settings.globalShortcut);

  useEffect(() => {
    setShortcutDraft(settings.globalShortcut);
  }, [settings.globalShortcut]);

  useEffect(() => {
    void api.getConnectionInfo().then(setConnInfo).catch(() => {});
  }, []);

  const patch = (partial: Partial<DesktopSettings>) => {
    void onSave({ ...settings, ...partial });
  };

  return (
    <div className="tile frost subpage-tile">
      <div className="subpage-scroll">
        {/* General & Windows Windowing */}
        <div className="settings-card">
          <div className="settings-card-title">{t.secGeneral}</div>

          <div className="setting-row">
            <span className="setting-label">{t.language}</span>
            <div className="chip-row">
              {(["zh-CN", "en"] as Language[]).map((lang) => (
                <button
                  key={lang}
                  type="button"
                  className={`seg-btn ${settings.language === lang ? "active" : ""}`}
                  onClick={() => patch({ language: lang })}
                >
                  {lang === "zh-CN" ? "简体中文" : "English"}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <span className="setting-label">{t.theme}</span>
            <div className="chip-row">
              {(
                [
                  ["system", t.themeSystem],
                  ["light", t.themeLight],
                  ["dark", t.themeDark],
                ] as [ThemeMode, string][]
              ).map(([mode, label]) => (
                <button
                  key={mode}
                  type="button"
                  className={`seg-btn ${settings.theme === mode ? "active" : ""}`}
                  onClick={() => patch({ theme: mode })}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-label">
              <span>{t.showInTaskbar}</span>
              <span className="setting-hint">{t.showInTaskbarHint}</span>
            </div>
            <Switch
              checked={settings.showInTaskbar}
              onChange={(v) => patch({ showInTaskbar: v })}
            />
          </div>

          <div className="setting-row">
            <span className="setting-label">{t.pinOnTop}</span>
            <Switch
              checked={settings.panelPinned}
              onChange={(v) => patch({ panelPinned: v })}
            />
          </div>

          <div className="setting-row">
            <span className="setting-label">{t.autostart}</span>
            <Switch
              checked={settings.autostart}
              onChange={(v) => patch({ autostart: v })}
            />
          </div>

          <div className="field-group">
            <label className="field-label">{t.globalShortcut}</label>
            <div style={{ display: "flex", gap: 6 }}>
              <input
                className="field-input"
                value={shortcutDraft}
                placeholder="Alt+Shift+Space"
                onChange={(e) => setShortcutDraft(e.target.value)}
              />
              <button
                type="button"
                className="btn-secondary"
                onClick={() => patch({ globalShortcut: shortcutDraft.trim() })}
              >
                {t.save}
              </button>
            </div>
          </div>

          <div className="chip-row">
            <button
              type="button"
              className="btn-secondary"
              onClick={() => void api.snapPanelRight()}
            >
              {t.snapRight}
            </button>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => void api.sendTestNotification()}
            >
              {t.testNotify}
            </button>
          </div>
        </div>

        {/* Edge Capsule Settings */}
        <div className="settings-card">
          <div className="settings-card-title">{t.secCapsule}</div>

          <div className="setting-row">
            <span className="setting-label">{t.capsuleEnabled}</span>
            <Switch
              checked={settings.capsuleEnabled}
              onChange={(v) => patch({ capsuleEnabled: v })}
            />
          </div>

          <div className="field-group">
            <span className="field-label">{t.capsuleEdge}</span>
            <div className="chip-row">
              {(
                [
                  ["right", t.edgeRight],
                  ["left", t.edgeLeft],
                  ["top", t.edgeTop],
                ] as [DockEdge, string][]
              ).map(([edge, label]) => (
                <button
                  key={edge}
                  type="button"
                  className={`seg-btn ${settings.capsuleEdge === edge ? "active" : ""}`}
                  onClick={() =>
                    patch({
                      capsuleEdge: edge,
                      capsuleAnchor: edge === "top" ? 0.5 : 0.24,
                    })
                  }
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <span className="setting-label">{t.quietFullscreen}</span>
            <Switch
              checked={settings.quietFullscreen}
              onChange={(v) => patch({ quietFullscreen: v })}
            />
          </div>
        </div>

        <div className="settings-card">
          <div className="settings-card-title">{settings.language === "en" ? "AI usage" : "AI 用量"}</div>
          <div className="setting-row">
            <span className="setting-label">{settings.language === "en" ? "VibeBar in capsule" : "胶囊显示 VibeBar"}</span>
            <Switch checked={settings.vibeEnabled} onChange={(vibeEnabled) => patch({ vibeEnabled })} />
          </div>
          {settings.vibeEnabled && <>
            <div className="setting-row">
              <span className="setting-label">{settings.language === "en" ? "Provider" : "常显平台"}</span>
              <span className="setting-hint">{settings.language === "en" ? "Follows VibeBar selection" : "跟随 VibeBar 当前选择"}</span>
            </div>
            <div className="setting-row">
              <span className="setting-label">{settings.language === "en" ? "Show first" : "优先显示"}</span>
              <div className="chip-row">
                {(["weekly", "five_hour"] as const).map((id) => (
                  <button type="button" key={id} className={`seg-btn ${settings.vibeWindow === id ? "active" : ""}`}
                    onClick={() => patch({ vibeWindow: id })}>
                    {id === "weekly" ? (settings.language === "en" ? "Weekly" : "每周") : (settings.language === "en" ? "5 hours" : "5 小时")}
                  </button>
                ))}
              </div>
            </div>
            <span className="setting-hint">{settings.language === "en"
              ? "The capsule shows both balances when available. Keep VibeBar running with Show Today's Tokens enabled."
              : "有两项额度时，胶囊会同时显示。请保持 VibeBar 运行，并在「顶部状态栏」打开「显示今日 Token」。"}</span>
          </>}
        </div>

        {/* Local SQLite & TodoCue Compatibility */}
        <div className="settings-card">
          <div className="settings-card-title">{t.secCompat}</div>

          <div className="field-group">
            <span className="field-label">{t.localApiLabel}</span>
            <div className="code-box">
              {connInfo?.connection
                ? `${connInfo.connection.baseUrl}/v1 (PID ${connInfo.connection.pid})`
                : "Starting…"}
            </div>
          </div>

          <div className="field-group">
            <span className="field-label">{t.dbPathLabel}</span>
            <div className="code-box">
              {connInfo?.databasePath ?? "~/.todocue/todocue.sqlite"}
            </div>
          </div>

          <button
            type="button"
            className="btn-secondary"
            onClick={() => void api.openDataFolder()}
          >
            {t.openDataDir}
          </button>
        </div>
      </div>

      <div className="subpage-footer">
        <span style={{ fontSize: 11, color: "var(--muted)" }}>
          TodoCue Windows · Rust Engine v0.1
        </span>
        <button type="button" className="btn-primary" onClick={onClose}>
          {t.back}
        </button>
      </div>
    </div>
  );
}
