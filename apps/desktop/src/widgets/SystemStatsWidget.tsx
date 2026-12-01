import { ArrowDown, ArrowUp, Cpu, MemoryStick } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { formatBytes, formatBytesPerSec, formatPercent } from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function SystemStatsWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const { systemStats } = useHudStore();

  const cpu = systemStats ? formatPercent(systemStats.cpu_percent, i18n.language) : '—';
  const ram = systemStats
    ? t('system_stats.ram_pair', {
        used: formatBytes(systemStats.memory_used_bytes, i18n.language),
        total: formatBytes(systemStats.memory_total_bytes, i18n.language),
      })
    : '—';
  const tx = systemStats
    ? formatBytesPerSec(systemStats.net_tx_bytes_per_sec, i18n.language)
    : '—';
  const rx = systemStats
    ? formatBytesPerSec(systemStats.net_rx_bytes_per_sec, i18n.language)
    : '—';

  const tiles = [
    {
      key: 'cpu',
      label: t('system_stats.cpu'),
      value: cpu,
      icon: <Cpu className="w-3.5 h-3.5 text-sky-400" />,
    },
    {
      key: 'ram',
      label: t('system_stats.ram'),
      value: ram,
      icon: <MemoryStick className="w-3.5 h-3.5 text-fuchsia-400" />,
    },
    {
      key: 'upload',
      label: t('system_stats.upload'),
      value: tx,
      icon: <ArrowUp className="w-3.5 h-3.5 text-orange-400" />,
    },
    {
      key: 'download',
      label: t('system_stats.download'),
      value: rx,
      icon: <ArrowDown className="w-3.5 h-3.5 text-emerald-400" />,
    },
  ];

  return (
    <WidgetCard
      title={t('widgets.system_stats')}
      icon={<Cpu className="w-3.5 h-3.5 text-sky-400" />}
      {...chrome}
    >
      <div className="grid grid-cols-2 grid-rows-2 gap-1.5 flex-1 min-h-0">
        {tiles.map((tile) => (
          <div
            key={tile.key}
            className="flex flex-col items-center justify-center gap-0.5 rounded-xl toprail-tile px-1.5 py-1 text-center min-w-0"
          >
            {tile.icon}
            <span className="text-[9.5px] font-medium text-white/55 truncate max-w-full">
              {tile.label}
            </span>
            <span className="text-[11px] font-bold tabular-nums text-white truncate max-w-full">
              {tile.value}
            </span>
          </div>
        ))}
      </div>
    </WidgetCard>
  );
}
