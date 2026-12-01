import { Minus, Pause, Play, Plus, RotateCcw, SkipForward, Timer } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { formatClockSecs } from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type { FocusTimerMode } from '@/types/protocol';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

const MODES: readonly FocusTimerMode[] = ['stopwatch', 'countdown', 'pomodoro'];
const COUNTDOWN_PRESETS = [5, 15, 25];

export function FocusTimerWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const { focusTimer, controlTimer } = useHudStore();

  const mode: FocusTimerMode = focusTimer?.mode ?? 'pomodoro';
  const running = focusTimer?.running ?? false;
  const displaySecs =
    mode === 'stopwatch'
      ? focusTimer?.elapsed_secs ?? 0
      : focusTimer?.remaining_secs ?? 25 * 60;

  const phaseColor =
    focusTimer?.phase === 'short_break' || focusTimer?.phase === 'long_break'
      ? 'bg-emerald-400/20 text-emerald-300'
      : 'bg-pink-400/20 text-pink-300';

  return (
    <WidgetCard
      title={t('widgets.focus_timer')}
      icon={<Timer className="w-3.5 h-3.5 text-pink-400" />}
      headerRight={
        mode === 'pomodoro' && focusTimer ? (
          <span className={`px-1.5 py-0.5 rounded-full text-[9.5px] font-bold ${phaseColor}`}>
            {t(`focus_timer.phase_${focusTimer.phase}`)}
          </span>
        ) : null
      }
      {...chrome}
    >
      <div className="flex flex-col justify-between h-full gap-1.5 min-h-0">
        {/* 3-mode selector */}
        <div className="grid grid-cols-3 gap-1 p-0.5 rounded-full bg-white/[0.06] shrink-0">
          {MODES.map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => void controlTimer({ kind: 'set_mode', mode: m })}
              className={`py-0.5 rounded-full text-[9.5px] font-semibold transition-colors truncate ${
                mode === m
                  ? 'bg-white/20 text-white'
                  : 'text-white/55 hover:text-white/85'
              }`}
            >
              {t(`focus_timer.mode_${m}`)}
            </button>
          ))}
        </div>

        {/* Main digital clock + contextual controls */}
        <div className="flex flex-col items-center justify-center flex-1 gap-1">
          <div className="flex items-center gap-2">
            {mode === 'countdown' && (
              <button
                type="button"
                onClick={() => void controlTimer({ kind: 'adjust_countdown_secs', delta: -60 })}
                aria-label={t('focus_timer.decrease_minute')}
                className="w-5 h-5 rounded-full bg-white/10 hover:bg-white/18 flex items-center justify-center text-white/80"
              >
                <Minus className="w-3 h-3" />
              </button>
            )}
            <span className="text-[24px] font-bold tabular-nums tracking-tight text-white leading-none">
              {formatClockSecs(displaySecs)}
            </span>
            {mode === 'countdown' && (
              <button
                type="button"
                onClick={() => void controlTimer({ kind: 'adjust_countdown_secs', delta: 60 })}
                aria-label={t('focus_timer.increase_minute')}
                className="w-5 h-5 rounded-full bg-white/10 hover:bg-white/18 flex items-center justify-center text-white/80"
              >
                <Plus className="w-3 h-3" />
              </button>
            )}
          </div>

          {mode === 'countdown' && (
            <div className="flex items-center gap-1">
              {COUNTDOWN_PRESETS.map((mins) => (
                <button
                  key={mins}
                  type="button"
                  onClick={() => void controlTimer({ kind: 'set_countdown_secs', secs: mins * 60 })}
                  className="px-1.5 py-0.5 rounded-full bg-white/8 hover:bg-white/16 text-[9.5px] font-semibold tabular-nums text-white/75"
                >
                  {t('focus_timer.preset_minutes', { minutes: mins })}
                </button>
              ))}
            </div>
          )}

          {mode === 'pomodoro' && focusTimer && (
            <div
              className="flex items-center gap-1.5"
              title={t('focus_timer.cycle_progress', { count: focusTimer.completed_pomodoros })}
            >
              {[0, 1, 2, 3].map((dot) => {
                const filled = dot < focusTimer.completed_pomodoros % 4;
                return (
                  <span
                    key={dot}
                    className={`w-2 h-2 rounded-full transition-colors ${
                      filled ? 'bg-pink-400' : 'bg-white/18'
                    }`}
                  />
                );
              })}
            </div>
          )}
        </div>

        {/* Transport buttons */}
        <div className="flex items-center justify-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => void controlTimer({ kind: 'reset' })}
            aria-label={t('common.reset')}
            title={t('common.reset')}
            className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/18 flex items-center justify-center text-white/75 hover:text-white transition-colors"
          >
            <RotateCcw className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={() => void controlTimer({ kind: 'toggle_running' })}
            className={`inline-flex items-center justify-center gap-1 px-4 h-7 rounded-full text-[11px] font-bold transition-colors ${
              running
                ? 'bg-amber-400 hover:bg-amber-300 text-slate-950'
                : 'bg-pink-400 hover:bg-pink-300 text-slate-950'
            }`}
          >
            {running ? (
              <>
                <Pause className="w-3 h-3 fill-current" />
                <span>{t('focus_timer.pause')}</span>
              </>
            ) : (
              <>
                <Play className="w-3 h-3 fill-current" />
                <span>{t('focus_timer.start')}</span>
              </>
            )}
          </button>

          {mode === 'pomodoro' && (
            <button
              type="button"
              onClick={() => void controlTimer({ kind: 'skip_phase' })}
              aria-label={t('focus_timer.skip_phase')}
              title={t('focus_timer.skip_phase')}
              className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/18 flex items-center justify-center text-white/75 hover:text-white transition-colors"
            >
              <SkipForward className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>
    </WidgetCard>
  );
}
