import { GitBranch, Pin, PinOff } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function GitStatusWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const { gitStatus, toggleGitPin } = useHudStore();

  const dirtyCount =
    (gitStatus?.staged_count ?? 0) +
    (gitStatus?.unstaged_count ?? 0) +
    (gitStatus?.untracked_count ?? 0);

  const insertions =
    gitStatus?.changed_files.reduce((acc, f) => acc + (f.insertions ?? 0), 0) ?? 0;
  const deletions =
    gitStatus?.changed_files.reduce((acc, f) => acc + (f.deletions ?? 0), 0) ?? 0;

  return (
    <WidgetCard
      title={gitStatus?.is_repo && gitStatus.repo_name ? gitStatus.repo_name : t('widgets.git_status')}
      icon={<GitBranch className="w-3.5 h-3.5 text-orange-400" />}
      headerRight={
        gitStatus?.is_repo ? (
          <button
            type="button"
            onClick={() => void toggleGitPin()}
            title={
              gitStatus.pinned_manually ? t('git_status.unpin_repo') : t('git_status.pin_repo')
            }
            aria-label={
              gitStatus.pinned_manually ? t('git_status.unpin_repo') : t('git_status.pin_repo')
            }
            className={`inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full text-[9.5px] font-semibold transition-colors ${
              gitStatus.pinned_manually
                ? 'bg-amber-400/20 text-amber-300'
                : 'bg-white/8 text-white/60 hover:text-white'
            }`}
          >
            {gitStatus.pinned_manually ? (
              <>
                <Pin className="w-2.5 h-2.5" />
                <span>{t('git_status.pinned_badge')}</span>
              </>
            ) : (
              <>
                <PinOff className="w-2.5 h-2.5" />
                <span>{t('git_status.synced_badge')}</span>
              </>
            )}
          </button>
        ) : null
      }
      {...chrome}
    >
      {!gitStatus || !gitStatus.is_repo ? (
        <div className="flex flex-col items-center justify-center flex-1 text-center gap-1 px-2">
          <GitBranch className="w-5 h-5 text-white/30" />
          <span className="text-[11px] font-medium text-white/65">{t('git_status.not_a_repo')}</span>
          <span className="text-[9.5px] text-white/45">{t('git_status.not_a_repo_hint')}</span>
        </div>
      ) : (
        <div className="flex flex-col justify-between h-full gap-1.5 text-start min-h-0">
          <div className="flex items-center justify-between gap-1.5 min-w-0">
            <div className="flex items-center gap-1.5 min-w-0">
              <GitBranch className="w-4 h-4 text-orange-400 shrink-0" />
              <span className="text-[13.5px] font-bold text-white truncate">
                {gitStatus.detached_head
                  ? t('git_status.detached_head')
                  : gitStatus.branch ?? t('common.unknown')}
              </span>
            </div>
            {(gitStatus.ahead > 0 || gitStatus.behind > 0) && (
              <span className="text-[10.5px] font-semibold tabular-nums text-sky-300 shrink-0">
                {t('git_status.ahead_behind', {
                  ahead: gitStatus.ahead,
                  behind: gitStatus.behind,
                })}
              </span>
            )}
          </div>

          <div className="flex items-center justify-between gap-1.5 text-[11px]">
            <div className="flex items-center gap-1.5 min-w-0">
              <span
                className={`w-2 h-2 rounded-full shrink-0 ${
                  dirtyCount > 0 ? 'bg-amber-400' : 'bg-emerald-400'
                }`}
              />
              <span className="font-semibold text-white/85 truncate tabular-nums">
                {dirtyCount > 0
                  ? t('git_status.dirty_files', { count: dirtyCount })
                  : t('git_status.clean_tree')}
              </span>
            </div>

            {(insertions > 0 || deletions > 0) && (
              <span className="text-[10.5px] font-mono font-semibold tabular-nums shrink-0">
                <span className="text-emerald-300">+{insertions}</span>
                <span className="text-white/35 mx-0.5">/</span>
                <span className="text-rose-300">-{deletions}</span>
              </span>
            )}
          </div>

          {gitStatus.last_commit_subject && (
            <p className="text-[10.5px] text-white/58 line-clamp-2 leading-snug">
              {gitStatus.last_commit_subject}
            </p>
          )}

          <div className="flex items-center justify-between text-[10px] text-white/50 pt-0.5 mt-auto">
            <span className="tabular-nums">
              {t('git_status.staged_short', { count: gitStatus.staged_count })}
            </span>
            <span className="truncate max-w-[100px] font-mono text-white/40">
              {gitStatus.changed_files[0]?.path.split('/').pop() ?? ''}
            </span>
          </div>
        </div>
      )}
    </WidgetCard>
  );
}
