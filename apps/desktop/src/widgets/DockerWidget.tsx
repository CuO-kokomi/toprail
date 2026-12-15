import { Box, Play, RefreshCw, RotateCw, Square } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function DockerWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const { docker, refreshDocker, controlDocker } = useHudStore();

  const runningCount = docker?.containers.filter((c) => c.running).length ?? 0;
  const totalCount = docker?.containers.length ?? 0;

  return (
    <WidgetCard
      title={docker?.runtime_kind ? docker.runtime_kind : t('widgets.docker')}
      headerRight={
        <div className="flex items-center gap-1">
          {docker?.daemon_available && totalCount > 0 && (
            <span
              title={t('docker.running_count', { running: runningCount, total: totalCount })}
              className="px-1.5 py-0.5 rounded-full bg-white/[0.08] text-[10.5px] font-semibold text-white/75 tabular-nums whitespace-nowrap"
            >
              {runningCount}/{totalCount}
            </span>
          )}
          <button
            type="button"
            onClick={() => void refreshDocker()}
            aria-label={t('common.refresh')}
            title={t('common.refresh')}
            className="p-0.5 text-white/55 hover:text-white transition-colors"
          >
            <RefreshCw className="w-3 h-3" />
          </button>
        </div>
      }
      {...chrome}
    >
      {!docker || !docker.daemon_available ? (
        <div className="flex flex-col items-center justify-center flex-1 text-center gap-1 px-2">
          <Box className="w-5 h-5 text-white/30" />
          <span className="text-[12px] font-semibold text-white/65">
            {t('docker.offline_title')}
          </span>
          <span className="text-[10.5px] text-white/45 leading-snug">
            {t('docker.offline_hint')}
          </span>
        </div>
      ) : docker.containers.length === 0 ? (
        <div className="flex items-center justify-center flex-1 text-[12px] text-white/55">
          {t('docker.no_containers')}
        </div>
      ) : (
        <div className="flex flex-col gap-1 flex-1 min-h-0 overflow-y-auto toprail-scroll pe-0.5">
          {docker.containers.map((c) => (
            <div
              key={c.id}
              className="flex items-center justify-between gap-1 rounded-lg toprail-tile px-2 py-1 text-start"
            >
              <div className="flex items-center gap-1.5 min-w-0 flex-1">
                <span
                  className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                    c.running ? 'bg-emerald-400' : 'bg-white/30'
                  }`}
                />
                <div className="min-w-0 flex-1">
                  <div className="text-[11.5px] font-semibold text-white/90 truncate leading-tight">
                    {c.name}
                  </div>
                  <div className="text-[10px] text-white/45 truncate font-mono leading-tight">
                    {c.ports.length > 0 ? `:${c.ports.join(', :')}` : c.image}
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-0.5 shrink-0">
                {c.running ? (
                  <>
                    <button
                      type="button"
                      onClick={() => void controlDocker(c.id, 'restart')}
                      aria-label={t('docker.restart', { name: c.name })}
                      title={t('docker.restart', { name: c.name })}
                      className="p-0.5 rounded hover:bg-white/14 text-white/65 hover:text-sky-300 transition-colors"
                    >
                      <RotateCw className="w-2.5 h-2.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => void controlDocker(c.id, 'stop')}
                      aria-label={t('docker.stop', { name: c.name })}
                      title={t('docker.stop', { name: c.name })}
                      className="p-0.5 rounded hover:bg-white/14 text-white/65 hover:text-rose-400 transition-colors"
                    >
                      <Square className="w-2.5 h-2.5 fill-current" />
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    onClick={() => void controlDocker(c.id, 'start')}
                    aria-label={t('docker.start', { name: c.name })}
                    title={t('docker.start', { name: c.name })}
                    className="p-0.5 rounded hover:bg-white/14 text-white/65 hover:text-emerald-400 transition-colors"
                  >
                    <Play className="w-2.5 h-2.5 fill-current" />
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>
      )}
    </WidgetCard>
  );
}
