import { useEffect, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import {
  AlertTriangle,
  BookOpen,
  CheckCircle2,
  ChevronRight,
  Download,
  ExternalLink,
  FileText,
  Github,
  Loader2,
  RefreshCw,
  Scale,
  Sparkles,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import packageJson from '../../package.json';
import toprailAppIcon from '@/assets/toprail-app-icon.png';
import { isTauriRuntime } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

const GITHUB_REPO_URL = 'https://github.com/CuO-kokomi/toprail';
const DEFAULT_RELEASES_URL = 'https://github.com/CuO-kokomi/toprail/releases';

function ToprailBrandEmblem({ size = 48 }: { size?: number }) {
  return (
    <img
      src={toprailAppIcon}
      alt="Toprail"
      width={size}
      height={size}
      draggable={false}
      style={{ width: size, height: size }}
      className="shrink-0 rounded-[13px] object-contain select-none pointer-events-none drop-shadow-[0_6px_16px_rgba(0,0,0,0.28)]"
    />
  );
}

function UpdateToggleRow({
  label,
  description,
  checked,
  onChange,
  testId,
}: {
  label: string;
  description: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  testId?: string;
}) {
  return (
    <div className="flex items-center justify-between gap-2.5 rounded-xl bg-white/[0.05] border border-white/10 px-3 py-2">
      <div className="min-w-0">
        <div className="text-[12.5px] font-semibold text-white leading-tight">{label}</div>
        <div className="text-[11px] text-white/55 leading-snug mt-0.5">{description}</div>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        data-setting-toggle={testId}
        onClick={() => onChange(!checked)}
        className={`relative w-9 h-5 rounded-full transition-colors shrink-0 cursor-pointer ${
          checked ? 'bg-[var(--toprail-accent)]' : 'bg-white/15'
        }`}
      >
        <span
          className={`absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform ${
            checked ? 'translate-x-4' : 'translate-x-0'
          }`}
        />
      </button>
    </div>
  );
}

export function AboutView({ compact = false, onClose }: ViewProps) {
  const { t } = useTranslation();
  const {
    settings,
    updateSettings,
    updateStatus,
    checkForUpdates,
    installAvailableUpdate,
    openUrl,
    setOverlayTab,
    setInlineMode,
  } = useHudStore();

  const [tauriVersion, setTauriVersion] = useState<string | null>(null);
  const [checkingLocal, setCheckingLocal] = useState(false);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    void getVersion()
      .then((ver) => {
        if (active && ver) setTauriVersion(ver);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, []);

  const currentVersion =
    tauriVersion || updateStatus?.current_version || packageJson.version || '1.2.1';
  const phase = checkingLocal ? 'checking' : (updateStatus?.phase ?? 'idle');
  const isBusy =
    phase === 'checking' ||
    phase === 'downloading' ||
    phase === 'verifying' ||
    phase === 'installing';

  const releasesUrl = updateStatus?.release_url || DEFAULT_RELEASES_URL;

  const handleCheckUpdates = async () => {
    if (isBusy) return;
    setCheckingLocal(true);
    try {
      await checkForUpdates();
    } finally {
      setCheckingLocal(false);
    }
  };

  const handleInstallUpdate = async () => {
    if (isBusy) return;
    await installAvailableUpdate();
  };

  const trimmedNotes = updateStatus?.release_notes
    ? updateStatus.release_notes.trim().split('\n').slice(0, 6).join('\n')
    : null;

  return (
    <div
      data-about-view="true"
      className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2.5' : 'gap-3.5'}`}
    >
      {/* Header */}
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="min-w-0">
          <h2 className="text-[15.5px] font-bold text-white truncate">
            {t('about_view.title')}
          </h2>
          <p className="text-[12px] text-white/55 truncate">{t('about_view.subtitle')}</p>
        </div>

        {compact && onClose && (
          <button
            type="button"
            onClick={onClose}
            aria-label={t('common.close')}
            className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75 shrink-0"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </div>

      {/* Scrollable Body */}
      <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-3">
        {/* Brand Identity Hero Card */}
        <div className="rounded-2xl toprail-tile px-4 py-3.5 flex items-center justify-between gap-4">
          <div className="flex items-center gap-3.5 min-w-0">
            <ToprailBrandEmblem size={compact ? 42 : 52} />
            <div className="min-w-0 flex flex-col gap-0.5">
              <div className="flex items-center gap-2 flex-wrap">
                <span className="text-[18px] font-bold tracking-tight text-white leading-tight">
                  {t('app.name')}
                </span>
                <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[var(--toprail-accent)]/18 border border-[var(--toprail-accent)]/35 text-[11.5px] font-mono font-bold text-teal-200 tabular-nums">
                  <span>{t('about_view.version_label')}</span>
                  <span>v{currentVersion}</span>
                </span>
              </div>
              <p className="text-[12.5px] text-white/65 leading-snug">
                {t('about_view.subtitle')}
              </p>
            </div>
          </div>

          <button
            type="button"
            data-about-open-guide-btn="true"
            onClick={() => {
              if (compact) {
                setInlineMode('guide');
              } else {
                setOverlayTab('guide');
              }
            }}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-white/10 hover:bg-white/18 border border-white/12 text-[12px] font-semibold text-white transition-colors shrink-0 cursor-pointer"
            title={t('about_view.open_guide_desc')}
          >
            <BookOpen className="w-3.5 h-3.5 text-[var(--toprail-accent)] shrink-0" />
            <span>{t('about_view.open_guide')}</span>
            <ChevronRight className="w-3.5 h-3.5 text-white/55 shrink-0" />
          </button>
        </div>

        {/* Integrated Updates Card */}
        <div
          data-about-updates-card="true"
          className="rounded-2xl toprail-tile px-4 py-3.5 flex flex-col gap-2.5"
        >
          <div className="flex items-center justify-between gap-3 flex-wrap">
            <div className="flex items-center gap-2.5 min-w-0">
              {phase === 'checking' ||
              phase === 'downloading' ||
              phase === 'verifying' ||
              phase === 'installing' ? (
                <div className="w-8 h-8 rounded-full bg-sky-400/18 text-sky-300 flex items-center justify-center shrink-0">
                  <Loader2 className="w-4 h-4 animate-spin" />
                </div>
              ) : phase === 'available' ? (
                <div className="w-8 h-8 rounded-full bg-emerald-400/20 text-emerald-300 flex items-center justify-center shrink-0">
                  <Sparkles className="w-4 h-4" />
                </div>
              ) : phase === 'up_to_date' || phase === 'ready_to_restart' ? (
                <div className="w-8 h-8 rounded-full bg-emerald-400/18 text-emerald-300 flex items-center justify-center shrink-0">
                  <CheckCircle2 className="w-4 h-4" />
                </div>
              ) : phase === 'error' ? (
                <div className="w-8 h-8 rounded-full bg-rose-400/18 text-rose-300 flex items-center justify-center shrink-0">
                  <AlertTriangle className="w-4 h-4" />
                </div>
              ) : (
                <div className="w-8 h-8 rounded-full bg-white/10 text-white/75 flex items-center justify-center shrink-0">
                  <RefreshCw className="w-4 h-4" />
                </div>
              )}

              <div className="min-w-0">
                <div className="flex items-center gap-2 flex-wrap">
                  <div className="text-[13.5px] font-bold text-white leading-tight">
                    {phase === 'checking'
                      ? t('about_view.checking')
                      : phase === 'up_to_date'
                        ? t('about_view.up_to_date')
                        : phase === 'available' && updateStatus?.latest_version
                          ? t('about_view.update_available', {
                              version: updateStatus.latest_version,
                            })
                          : phase === 'downloading'
                            ? t('settings_view.update_status_downloading', {
                                percent: Math.round(updateStatus?.progress_percent ?? 0),
                              })
                            : phase === 'verifying'
                              ? t('settings_view.update_status_verifying')
                              : phase === 'installing'
                                ? t('about_view.installing')
                                : phase === 'ready_to_restart'
                                  ? t('settings_view.update_status_ready')
                                  : phase === 'error'
                                    ? t('about_view.check_failed', {
                                        error: updateStatus?.error ?? t('common.unknown'),
                                      })
                                    : t('about_view.check_updates')}
                  </div>
                  {phase === 'available' &&
                    updateStatus?.latest_version &&
                    settings.ignored_update_version &&
                    settings.ignored_update_version.trim().replace(/^v/i, '').toLowerCase() ===
                      updateStatus.latest_version.trim().replace(/^v/i, '').toLowerCase() && (
                      <span className="px-2 py-0.5 rounded-full bg-white/10 text-[10.5px] font-semibold text-white/60">
                        {t('update_modal.ignored_badge')}
                      </span>
                    )}
                </div>
                <div className="text-[11.5px] text-white/55 tabular-nums mt-0.5">
                  {t('about_view.version_label')}: v{currentVersion}
                  {updateStatus?.latest_version && phase === 'available'
                    ? ` → v${updateStatus.latest_version}`
                    : ''}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              {(phase === 'available' ||
                (phase === 'error' && Boolean(updateStatus?.latest_version && updateStatus?.asset_url))) && (
                <button
                  type="button"
                  data-about-install-btn="true"
                  disabled={isBusy}
                  onClick={() => void handleInstallUpdate()}
                  className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-full bg-[var(--toprail-accent)] hover:brightness-110 disabled:opacity-50 text-slate-950 text-[12.5px] font-bold transition-all cursor-pointer"
                >
                  <Download className="w-3.5 h-3.5" />
                  <span>{t('about_view.install_now')}</span>
                </button>
              )}

              <button
                type="button"
                data-about-check-updates-btn="true"
                disabled={isBusy}
                onClick={() => void handleCheckUpdates()}
                className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full text-[12.5px] font-semibold transition-colors cursor-pointer disabled:opacity-55 ${
                  phase === 'available' ||
                  (phase === 'error' && Boolean(updateStatus?.latest_version && updateStatus?.asset_url))
                    ? 'bg-white/10 hover:bg-white/18 text-white/85'
                    : 'bg-[var(--toprail-accent)] hover:brightness-110 text-slate-950 font-bold'
                }`}
              >
                <RefreshCw className={`w-3.5 h-3.5 ${phase === 'checking' ? 'animate-spin' : ''}`} />
                <span>
                  {phase === 'checking' ? t('about_view.checking') : t('about_view.check_updates')}
                </span>
              </button>
            </div>
          </div>

          {/* Download / Install Progress Bar */}
          {(phase === 'downloading' || phase === 'verifying' || phase === 'installing') && (
            <div className="w-full h-1.5 rounded-full bg-white/10 overflow-hidden">
              <div
                className="h-full rounded-full bg-[var(--toprail-accent)] transition-all duration-300"
                style={{
                  width: `${
                    phase === 'downloading'
                      ? Math.max(8, Math.min(100, Math.round(updateStatus?.progress_percent ?? 15)))
                      : 100
                  }%`,
                }}
              />
            </div>
          )}

          {/* Release Notes Summary when an update is available */}
          {phase === 'available' && trimmedNotes && (
            <div className="rounded-xl bg-white/[0.05] border border-white/10 px-3 py-2 text-[11.5px] text-white/75 whitespace-pre-wrap leading-relaxed max-h-[110px] overflow-y-auto toprail-scroll">
              {trimmedNotes}
            </div>
          )}

          {/* Auto-Check & Auto-Install Update Preferences */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 pt-0.5">
            <UpdateToggleRow
              label={t('settings_view.auto_check_updates_label')}
              description={t('settings_view.auto_check_updates_desc')}
              checked={settings.auto_check_updates}
              testId="auto_check_updates"
              onChange={(val) => void updateSettings({ auto_check_updates: val })}
            />
            <UpdateToggleRow
              label={t('settings_view.auto_install_updates_label')}
              description={t('settings_view.auto_install_updates_desc')}
              checked={settings.auto_install_updates}
              testId="auto_install_updates"
              onChange={(val) =>
                void updateSettings({
                  auto_install_updates: val,
                  auto_check_updates: val ? true : settings.auto_check_updates,
                })
              }
            />
          </div>
        </div>

        {/* Quick Links & License Grid */}
        <div className="grid grid-cols-3 gap-2">
          <button
            type="button"
            onClick={() => void openUrl(GITHUB_REPO_URL)}
            className="rounded-xl toprail-tile hover:bg-white/[0.11] px-3 py-2.5 flex items-center justify-between gap-2 transition-colors text-start cursor-pointer"
          >
            <div className="flex items-center gap-2 min-w-0">
              <Github className="w-4 h-4 text-white/75 shrink-0" />
              <div className="min-w-0">
                <div className="text-[12.5px] font-semibold text-white truncate">
                  {t('about_view.github_repo')}
                </div>
                <div className="text-[10.5px] text-white/45 font-mono truncate">
                  CuO-kokomi/toprail
                </div>
              </div>
            </div>
            <ExternalLink className="w-3.5 h-3.5 text-white/45 shrink-0" />
          </button>

          <button
            type="button"
            onClick={() => void openUrl(releasesUrl)}
            className="rounded-xl toprail-tile hover:bg-white/[0.11] px-3 py-2.5 flex items-center justify-between gap-2 transition-colors text-start cursor-pointer"
          >
            <div className="flex items-center gap-2 min-w-0">
              <FileText className="w-4 h-4 text-sky-300/85 shrink-0" />
              <div className="min-w-0">
                <div className="text-[12.5px] font-semibold text-white truncate">
                  {t('about_view.release_notes')}
                </div>
                <div className="text-[10.5px] text-white/45 font-mono truncate">
                  GitHub Releases
                </div>
              </div>
            </div>
            <ExternalLink className="w-3.5 h-3.5 text-white/45 shrink-0" />
          </button>

          <div className="rounded-xl toprail-tile px-3 py-2.5 flex items-center gap-2 min-w-0">
            <Scale className="w-4 h-4 text-emerald-300/85 shrink-0" />
            <div className="min-w-0">
              <div className="text-[11px] font-medium text-white/50 truncate">
                {t('about_view.license_label')}
              </div>
              <div className="text-[12.5px] font-semibold text-white truncate">
                {t('about_view.license_value')}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
