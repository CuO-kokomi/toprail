import { ArrowDown, ArrowUp, Cpu, MemoryStick } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import {
  formatBytesCompact,
  formatBytesPerSecCompact,
  formatPercent,
} from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function SystemStatsWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const { systemStats } = useHudStore();

  const cpu = systemStats ? formatPercent(systemStats.cpu_percent, i18n.language) : '—';
  const ram = systemStats
    ? t('system_stats.ram_pair', {
        used: formatBytesCompact(systemStats.memory_used_bytes),
        total: formatBytesCompact(systemStats.memory_total_bytes),
      })
    : '—';
  const tx = systemStats ? formatBytesPerSecCompact(systemStats.net_tx_bytes_per_sec) : '—';
  const rx = systemStats ? formatBytesPerSecCompact(systemStats.net_rx_bytes_per_sec) : '—';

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
    <WidgetCard title={t('widgets.system_stats')} {...chrome}>
      <div className="grid grid-cols-2 grid-rows-2 gap-1.5 flex-1 min-h-0">
        {tiles.map((tile) => (
          <div
            key={tile.key}
            className="flex flex-col items-center justify-center gap-0.5 rounded-xl toprail-tile px-1 py-1 text-center min-w-0"
          >
            {tile.icon}
            <span className="text-[10.5px] font-medium text-white/55 whitespace-nowrap">
              {tile.label}
            </span>
            <span className="text-[11.5px] font-bold tabular-nums text-white whitespace-nowrap">
              {tile.value}
            </span>
          </div>
        ))}
      </div>
    </WidgetCard>
  );
}
