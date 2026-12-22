import { useEffect } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  FileDiff,
  RefreshCw,
  ShieldCheck,
  Trash2,
  Wrench,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon } from '@/components/AgentIcons';
import { useHudStore } from '@/stores/hudStore';
import type { AgentCapabilities, AgentId } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

const CAPABILITY_KEYS: Array<keyof AgentCapabilities> = [
  'live_status',
  'bidirectional_approval',
  'interactive_questions',
  'prompt_cache_ttl',
  'rate_limit_quota',
  'token_cost_telemetry',
  'session_resume',
];

export function HookDoctorView({ compact = false, onClose }: ViewProps) {
  const { t } = useTranslation();
  const {
    agents,
    doctorReport,
    installPreview,
    refreshDoctor,
    previewAgentHook,
    clearInstallPreview,
    installAgentHook,
    uninstallAgentHook,
    simulateTestApproval,
  } = useHudStore();

  useEffect(() => {
    void refreshDoctor();
  }, [refreshDoctor]);

  const agentName = (id: AgentId) => {
    const key = `agents.${id}`;
    const v = t(key);
    return v === key ? id : v;
  };

  return (
    <div className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}>
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="min-w-0">
          <h2 className="text-[15.5px] font-bold text-white truncate">{t('doctor_view.title')}</h2>
          <p className="text-[12px] text-white/55 truncate">{t('doctor_view.subtitle')}</p>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => void simulateTestApproval()}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-amber-400/20 hover:bg-amber-400/30 text-[12px] font-semibold text-amber-200 transition-colors"
          >
            <ShieldCheck className="w-3 h-3" />
            <span>{t('doctor_view.test_approval')}</span>
          </button>
          <button
            type="button"
            onClick={() => void refreshDoctor()}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[12.5px] font-semibold text-white/85"
          >
            <RefreshCw className="w-3 h-3" />
            <span>{t('doctor_view.run_doctor')}</span>
          </button>
          {compact && onClose && (
            <button
              type="button"
              onClick={onClose}
              aria-label={t('common.close')}
              className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>

      {/* Dry-run diff preview drawer */}
      {installPreview ? (
        <div className="flex flex-col flex-1 min-h-0 rounded-xl toprail-tile p-3 gap-2">
          <div className="flex items-center justify-between gap-2 shrink-0">
            <div className="flex items-center gap-2">
              <FileDiff className="w-4 h-4 text-[var(--toprail-accent)]" />
              <span className="text-[14px] font-bold text-white">
                {t('doctor_view.diff_modal_title', {
                  agent: agentName(installPreview.agent_id),
                })}
              </span>
            </div>
            <button
              type="button"
              onClick={clearInstallPreview}
              aria-label={t('common.close')}
              className="p-1 rounded-full hover:bg-white/10 text-white/70"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>

          <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll flex flex-col gap-2">
            {installPreview.changes.map((chg) => (
              <div key={chg.file_path} className="rounded-lg bg-black/40 border border-white/10 p-2.5">
                <div className="flex items-center justify-between gap-2 mb-1.5">
                  <span className="text-[12.5px] font-mono font-semibold text-sky-300 truncate">
                    {chg.file_path}
                  </span>
                  {chg.backup_path && (
                    <span className="text-[11.5px] text-emerald-300/80 shrink-0">
                      {t('doctor_view.backup_note', { path: chg.file_path })}
                    </span>
                  )}
                </div>
                <pre className="text-[12px] font-mono text-white/85 whitespace-pre-wrap leading-relaxed">
                  {chg.diff_preview}
                </pre>
              </div>
            ))}
          </div>

          <div className="flex items-center justify-end gap-2 shrink-0">
            <button
              type="button"
              onClick={clearInstallPreview}
              className="px-3 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[12.5px] font-semibold text-white/80"
            >
              {t('common.cancel')}
            </button>
            <button
              type="button"
              onClick={() => void installAgentHook(installPreview.agent_id)}
              className="inline-flex items-center gap-1 px-3 py-1 rounded-full bg-[var(--toprail-accent)] hover:brightness-110 text-slate-950 text-[12.5px] font-bold"
            >
              <ShieldCheck className="w-3.5 h-3.5" />
              <span>{t('doctor_view.apply_install')}</span>
            </button>
          </div>
        </div>
      ) : (
        <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-3">
          {/* System Diagnostics */}
          <div className="flex flex-col gap-1.5">
            <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45">
              {t('doctor_view.diagnostics_section')}
            </h3>
            <div className="grid grid-cols-2 gap-1.5">
              {(doctorReport?.checks ?? []).map((chk) => {
                const detailLabel =
                  chk.id === 'windowing_backend' && chk.detail_value
                    ? t(`doctor_view.windowing.${chk.detail_value}`, {
                        defaultValue: chk.detail_value,
                      })
                    : chk.detail_value;
                return (
                  <div
                    key={chk.id}
                    className="flex items-center justify-between gap-2 rounded-xl toprail-tile px-2.5 py-1.5"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      {chk.status === 'pass' ? (
                        <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                      ) : (
                        <AlertTriangle className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                      )}
                      <div className="min-w-0">
                        <div className="text-[12.5px] font-semibold text-white/90 truncate">
                          {t(`doctor_view.checks.${chk.id}`, { defaultValue: chk.id })}
                        </div>
                        {detailLabel && (
                          <div className="text-[11px] text-white/50 font-mono truncate">
                            {detailLabel}
                          </div>
                        )}
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5 shrink-0">
                      {chk.latency_ms !== null && (
                        <span className="text-[11.5px] font-mono text-emerald-300 tabular-nums">
                          {t('doctor_view.latency_ms', { ms: chk.latency_ms.toFixed(1) })}
                        </span>
                      )}
                      <span
                        className={`px-1.5 py-0.5 rounded-full text-[11px] font-bold ${
                          chk.status === 'pass'
                            ? 'bg-emerald-400/18 text-emerald-300'
                            : 'bg-amber-400/18 text-amber-300'
                        }`}
                      >
                        {t(`doctor_view.check_status.${chk.status}`)}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          {/* All 5 Agent Integrations */}
          <div className="flex flex-col gap-1.5">
            <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45">
              {t('doctor_view.integrations_section')}
            </h3>
            <div className="flex flex-col gap-1.5">
              {agents.map((agent) => (
                <div
                  key={agent.id}
                  className="flex items-center justify-between gap-2.5 rounded-xl toprail-tile px-3 py-2"
                >
                  <div className="flex items-center gap-2.5 min-w-0 flex-1">
                    <AgentBrandIcon agentId={agent.id} size={18} />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="text-[13.5px] font-bold text-white truncate">
                          {agentName(agent.id)}
                        </span>
                        {agent.version && (
                          <span className="text-[11.5px] font-mono text-white/45">
                            {t('app.version_badge', { version: agent.version })}
                          </span>
                        )}
                        <span
                          className={`px-1.5 py-0.5 rounded-full text-[11px] font-bold ${
                            !agent.installed
                              ? 'bg-white/10 text-white/50'
                              : agent.integration_installed
                                ? 'bg-emerald-400/20 text-emerald-300'
                                : 'bg-amber-400/20 text-amber-300'
                          }`}
                        >
                          {!agent.installed
                            ? t('doctor_view.status_missing_binary')
                            : agent.integration_installed
                              ? t('doctor_view.status_installed')
                              : t('doctor_view.status_not_installed')}
                        </span>
                      </div>
                      <div className="flex flex-wrap items-center gap-1 mt-1">
                        {CAPABILITY_KEYS.filter((k) => agent.capabilities[k]).map((cap) => (
                          <span
                            key={cap}
                            className="px-1.5 py-0.5 rounded bg-white/[0.06] text-[10.5px] font-medium text-white/65"
                          >
                            {t(`doctor_view.capabilities.${cap}`)}
                          </span>
                        ))}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-center gap-1.5 shrink-0">
                    <button
                      type="button"
                      onClick={() => void previewAgentHook(agent.id)}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[12px] font-semibold text-white/85"
                    >
                      <FileDiff className="w-3 h-3" />
                      <span>{t('doctor_view.preview_diff')}</span>
                    </button>

                    {agent.integration_installed ? (
                      <button
                        type="button"
                        onClick={() => void uninstallAgentHook(agent.id)}
                        aria-label={t('doctor_view.uninstall')}
                        title={t('doctor_view.uninstall')}
                        className="p-1.5 rounded-full bg-white/8 hover:bg-rose-500/25 text-white/60 hover:text-rose-300 transition-colors"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    ) : (
                      <button
                        type="button"
                        disabled={!agent.installed}
                        onClick={() => void installAgentHook(agent.id)}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-[var(--toprail-accent)] hover:brightness-110 disabled:opacity-40 text-slate-950 text-[12px] font-bold"
                      >
                        <Wrench className="w-3 h-3" />
                        <span>{t('doctor_view.install')}</span>
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
