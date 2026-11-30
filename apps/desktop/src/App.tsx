import { useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { motion } from 'motion/react';
import { Activity, Layers, Terminal } from 'lucide-react';
import { useHudStore } from '@/stores/hudStore';

function HudShell() {
  const { t } = useTranslation();
  const { expanded, setExpanded, fleet, agents, hydrate } = useHudStore();

  useEffect(() => {
    void hydrate();
  }, [hydrate]);

  const activeCount = fleet.sessions.length;
  const approvalCount = fleet.pending_approvals.length;

  return (
    <div className="flex w-full h-full items-start justify-center pt-0 pointer-events-none">
      <motion.div
        layout
        transition={{ type: 'spring', stiffness: 420, damping: 34 }}
        onMouseEnter={() => setExpanded(true)}
        onMouseLeave={() => setExpanded(false)}
        className="pointer-events-auto border border-white/12 bg-[var(--toprail-surface)] backdrop-blur-xl shadow-2xl overflow-hidden"
        style={{
          borderBottomLeftRadius: 20,
          borderBottomRightRadius: 20,
          borderTopLeftRadius: 0,
          borderTopRightRadius: 0,
          width: expanded ? 760 : 280,
          minHeight: expanded ? 188 : 38,
        }}
      >
        <div className="flex items-center justify-between px-4 h-[38px] text-xs font-medium text-white/85">
          <div className="flex items-center gap-2">
            <span className="inline-block h-2 w-2 rounded-full bg-[var(--toprail-accent)]" />
            <span className="font-semibold tracking-tight">{t('app.name')}</span>
          </div>
          <div className="flex items-center gap-2 text-white/60">
            {approvalCount > 0 ? (
              <span className="text-amber-400">
                {t('hud.pending_approvals', { count: approvalCount })}
              </span>
            ) : activeCount > 0 ? (
              <span>{t('hud.active_sessions', { count: activeCount })}</span>
            ) : (
              <span>{t('hud.idle')}</span>
            )}
          </div>
        </div>

        {expanded && (
          <div className="grid grid-cols-3 gap-2.5 px-3.5 pb-3.5 pt-1">
            <div className="rounded-xl bg-white/[0.05] border border-white/8 p-3">
              <div className="flex items-center gap-1.5 text-[11px] font-semibold text-white/65 mb-2">
                <Terminal className="w-3.5 h-3.5 text-[var(--toprail-accent)]" />
                <span>{t('widgets.agent_status')}</span>
              </div>
              <div className="text-xs text-white/50">
                {agents.length > 0 ? `${agents.length} adapters` : t('hud.idle')}
              </div>
            </div>
            <div className="rounded-xl bg-white/[0.05] border border-white/8 p-3">
              <div className="flex items-center gap-1.5 text-[11px] font-semibold text-white/65 mb-2">
                <Activity className="w-3.5 h-3.5 text-sky-400" />
                <span>{t('widgets.usage_cost')}</span>
              </div>
              <div className="text-xs text-white/50">$0.00</div>
            </div>
            <div className="rounded-xl bg-white/[0.05] border border-white/8 p-3">
              <div className="flex items-center gap-1.5 text-[11px] font-semibold text-white/65 mb-2">
                <Layers className="w-3.5 h-3.5 text-violet-400" />
                <span>{t('widgets.session_history')}</span>
              </div>
              <div className="text-xs text-white/50">FTS5 ready</div>
            </div>
          </div>
        )}
      </motion.div>
    </div>
  );
}

function OverlayShell() {
  const { t } = useTranslation();
  return (
    <div className="flex w-full h-full items-center justify-center p-4">
      <div className="w-full h-full rounded-2xl border border-white/12 bg-[var(--toprail-surface)] backdrop-blur-2xl p-5 text-white shadow-2xl">
        <h1 className="text-sm font-semibold text-white/90">{t('overlay.title')}</h1>
      </div>
    </div>
  );
}

export default function App() {
  const isOverlay = typeof window !== 'undefined' && window.location.hash === '#overlay';
  return isOverlay ? <OverlayShell /> : <HudShell />;
}
