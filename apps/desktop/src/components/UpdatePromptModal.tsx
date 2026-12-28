import { version as appVersion } from '../../package.json';
import { Download, ExternalLink, Loader2, Sparkles, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import toprailAppIcon from '@/assets/toprail-app-icon.png';
import { useHudStore } from '@/stores/hudStore';

function normalizeVersion(raw: string | null | undefined): string {
  return (raw ?? '').trim().replace(/^v/i, '').toLowerCase();
}

interface UpdatePromptModalProps {
  onDismissOverlay?: () => void;
}

export function UpdatePromptModal({ onDismissOverlay }: UpdatePromptModalProps) {
  const { t } = useTranslation();
  const {
    settings,
    updateStatus,
    updatePromptSnoozedVersion,
    snoozeUpdatePrompt,
    skipUpdateVersion,
    installAvailableUpdate,
    openUrl,
  } = useHudStore();

  const latestVersion = updateStatus?.latest_version?.trim() || null;
  const phase = updateStatus?.phase ?? 'idle';
  const showablePhase =
    phase === 'available' ||
    phase === 'downloading' ||
    phase === 'verifying' ||
    phase === 'installing' ||
    phase === 'ready_to_restart' ||
    (phase === 'error' && Boolean(updateStatus?.asset_url));

  if (!showablePhase || !latestVersion) {
    return null;
  }

  const normalizedLatest = normalizeVersion(latestVersion);
  const isIgnored =
    Boolean(settings.ignored_update_version) &&
    normalizeVersion(settings.ignored_update_version) === normalizedLatest;
  const isSnoozed =
    Boolean(updatePromptSnoozedVersion) &&
    normalizeVersion(updatePromptSnoozedVersion) === normalizedLatest;

  // Never interrupt the user if they skipped or snoozed this version, unless actively installing.
  const isBusy =
    phase === 'downloading' || phase === 'verifying' || phase === 'installing';
  if (!isBusy && phase !== 'ready_to_restart' && (isIgnored || isSnoozed)) {
    return null;
  }

  const currentVersion = updateStatus?.current_version || appVersion;
  const releaseNotes = updateStatus?.release_notes?.trim() || null;

  const handleRemindLater = () => {
    if (isBusy) return;
    snoozeUpdatePrompt(latestVersion);
    onDismissOverlay?.();
  };

  const handleSkipVersion = async () => {
    if (isBusy) return;
    await skipUpdateVersion(latestVersion);
    onDismissOverlay?.();
  };

  const handleUpdateNow = () => {
    if (isBusy) return;
    void installAvailableUpdate();
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="toprail-update-modal-title"
      data-update-prompt-modal="true"
      className="absolute inset-0 z-40 flex items-center justify-center bg-black/55 backdrop-blur-md p-4"
    >
      <div className="w-full max-w-[440px] rounded-2xl toprail-popover-glass border border-white/15 p-5 flex flex-col gap-3.5 shadow-2xl">
        {/* Top Row: Official App Icon + Version Title + Close (= Remind Later) */}
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <img
              src={toprailAppIcon}
              alt="Toprail"
              width={48}
              height={48}
              draggable={false}
              className="w-12 h-12 rounded-[13px] object-contain shrink-0 select-none pointer-events-none drop-shadow-[0_6px_14px_rgba(0,0,0,0.3)]"
            />
            <div className="min-w-0">
              <div className="inline-flex items-center gap-1.5 text-[11px] font-bold uppercase tracking-wider text-emerald-300">
                <Sparkles className="w-3 h-3" />
                <span>{t('update_modal.badge')}</span>
              </div>
              <h3
                id="toprail-update-modal-title"
                className="text-[16px] font-bold text-white leading-tight mt-0.5 truncate"
              >
                {t('update_modal.title', { version: latestVersion })}
              </h3>
              <p className="text-[12px] text-white/60 font-mono tabular-nums mt-0.5">
                v{currentVersion} → v{latestVersion}
              </p>
            </div>
          </div>

          {!isBusy && (
            <button
              type="button"
              onClick={handleRemindLater}
              aria-label={t('update_modal.remind_later')}
              className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/70 hover:text-white transition-colors shrink-0 cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* Subtitle / Release Notes */}
        <p
          className={`text-[12.5px] leading-relaxed ${
            phase === 'error' ? 'text-rose-300 font-medium' : 'text-white/75'
          }`}
        >
          {phase === 'downloading'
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
                    : t('update_modal.subtitle')}
        </p>

        {isBusy && (
          <div className="w-full h-1.5 rounded-full bg-white/12 overflow-hidden">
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

        {releaseNotes && (
          <div className="rounded-xl bg-white/[0.06] border border-white/10 px-3 py-2.5 flex flex-col gap-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[11px] font-bold uppercase tracking-wider text-white/55">
                {t('update_modal.release_notes')}
              </span>
              {updateStatus?.release_url && (
                <button
                  type="button"
                  onClick={() => void openUrl(updateStatus.release_url!)}
                  className="inline-flex items-center gap-1 text-[11px] font-semibold text-sky-300 hover:underline cursor-pointer"
                >
                  <span>GitHub</span>
                  <ExternalLink className="w-3 h-3" />
                </button>
              )}
            </div>
            <div className="text-[11.5px] text-white/75 whitespace-pre-wrap leading-relaxed max-h-[120px] overflow-y-auto toprail-scroll">
              {releaseNotes}
            </div>
          </div>
        )}

        {/* Action Buttons: Skip This Version | Remind Me Later | Update Now */}
        <div className="flex items-center justify-between gap-2 pt-1 flex-wrap">
          <button
            type="button"
            data-update-skip-btn="true"
            disabled={isBusy}
            onClick={() => void handleSkipVersion()}
            className="px-3 py-1.5 rounded-full text-[12px] font-semibold text-white/55 hover:text-white hover:bg-white/10 transition-colors disabled:opacity-45 cursor-pointer"
          >
            {t('update_modal.skip_version')}
          </button>

          <div className="flex items-center gap-2">
            <button
              type="button"
              data-update-later-btn="true"
              disabled={isBusy}
              onClick={handleRemindLater}
              className="px-3.5 py-1.5 rounded-full bg-white/10 hover:bg-white/18 text-[12.5px] font-semibold text-white/85 transition-colors disabled:opacity-45 cursor-pointer"
            >
              {t('update_modal.remind_later')}
            </button>

            <button
              type="button"
              data-update-now-btn="true"
              disabled={isBusy || phase === 'ready_to_restart'}
              onClick={handleUpdateNow}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-full bg-[var(--toprail-accent)] hover:brightness-110 text-slate-950 text-[12.5px] font-bold transition-all disabled:opacity-55 cursor-pointer"
            >
              {isBusy ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Download className="w-3.5 h-3.5" />
              )}
              <span>
                {isBusy ? t('about_view.installing') : t('update_modal.update_now')}
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
