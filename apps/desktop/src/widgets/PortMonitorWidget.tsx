import { useState } from 'react';
import { Check, ExternalLink, OctagonX, RefreshCw, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function PortMonitorWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const { ports, refreshPorts, killPort, openUrl } = useHudStore();
  const [confirmPort, setConfirmPort] = useState<number | null>(null);

  return (
    <WidgetCard
      title={t('widgets.port_monitor')}
      headerRight={
        <button
          type="button"
          onClick={() => void refreshPorts()}
          aria-label={t('common.refresh')}
          title={t('common.refresh')}
          className="p-0.5 text-white/55 hover:text-white transition-colors"
        >
          <RefreshCw className="w-3 h-3" />
        </button>
      }
      {...chrome}
    >
      {ports.length === 0 ? (
        <div className="flex flex-col items-center justify-center flex-1 text-center text-[12px] text-white/55">
          {t('port_monitor.empty')}
        </div>
      ) : (
        <div className="flex flex-col gap-1 flex-1 min-h-0 overflow-y-auto toprail-scroll pe-0.5">
          {ports.map((entry) => {
            const confirming = confirmPort === entry.port;
            return (
              <div
                key={`${entry.port}-${entry.pid}`}
                className="flex items-center justify-between gap-1 rounded-lg toprail-tile px-2 py-1 text-start"
              >
                {confirming ? (
                  <div className="flex items-center justify-between gap-1 w-full min-w-0">
                    <span className="text-[11px] font-semibold text-rose-300 tabular-nums whitespace-nowrap">
                      {t('port_monitor.confirm_kill', { port: entry.port })}
                    </span>
                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        aria-label={t('common.confirm')}
                        title={t('common.confirm')}
                        onClick={() => {
                          setConfirmPort(null);
                          void killPort(entry.pid, entry.port);
                        }}
                        className="w-5 h-5 rounded bg-rose-500 hover:bg-rose-400 text-white flex items-center justify-center"
                      >
                        <Check className="w-3 h-3" />
                      </button>
                      <button
                        type="button"
                        aria-label={t('common.cancel')}
                        title={t('common.cancel')}
                        onClick={() => setConfirmPort(null)}
                        className="w-5 h-5 rounded bg-white/12 hover:bg-white/20 text-white/80 flex items-center justify-center"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                ) : (
                  <>
                    <button
                      type="button"
                      onClick={() => void openUrl(`http://localhost:${entry.port}`)}
                      title={t('port_monitor.open_localhost', { port: entry.port })}
                      className="flex items-center gap-1 min-w-0 flex-1 group/port"
                    >
                      <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 shrink-0" />
                      <span className="text-[12px] font-mono font-bold tabular-nums text-cyan-300 shrink-0">
                        :{entry.port}
                      </span>
                      <span className="text-[11.5px] text-white/80 truncate group-hover/port:text-white">
                        {entry.process_name}
                      </span>
                      <ExternalLink className="w-2.5 h-2.5 text-white/45 hidden group-hover/port:inline-block shrink-0" />
                    </button>

                    <button
                      type="button"
                      onClick={() => setConfirmPort(entry.port)}
                      aria-label={t('port_monitor.kill_port', { port: entry.port })}
                      title={t('port_monitor.kill_port', { port: entry.port })}
                      className="p-0.5 rounded text-white/40 hover:text-rose-400 transition-colors shrink-0"
                    >
                      <OctagonX className="w-3 h-3" />
                    </button>
                  </>
                )}
              </div>
            );
          })}
        </div>
      )}
    </WidgetCard>
  );
}
