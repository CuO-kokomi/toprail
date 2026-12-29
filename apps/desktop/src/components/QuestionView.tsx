import { useIsPresent } from 'motion/react';
import { useEffect, useState } from 'react';
import { ArrowUpRight, CheckSquare, HelpCircle, Square } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, useAgentDisplayName } from '@/components/AgentIcons';
import type { QuestionAnswer, QuestionOption, QuestionRequest } from '@/types/protocol';

interface QuestionViewProps {
  request: QuestionRequest;
  projectName: string | null;
  onAnswer: (answer: QuestionAnswer) => void;
  onDeferToTerminal: () => void;
}

export function QuestionView({
  request,
  projectName,
  onAnswer,
  onDeferToTerminal,
}: QuestionViewProps) {
  const { t } = useTranslation();
  const present = useIsPresent();
  const agentName = useAgentDisplayName(request.agent_id);
  const [index, setIndex] = useState(0);
  const [answers, setAnswers] = useState<Record<string, string[]>>({});
  const [multiSelected, setMultiSelected] = useState<string[]>([]);

  // Reset question flow whenever a new request arrives.
  useEffect(() => {
    setIndex(0);
    setAnswers({});
    setMultiSelected([]);
  }, [request.request_id]);

  const item = request.questions[index];

  const commitAnswer = (selectedLabels: string[]) => {
    const nextAnswers: Record<string, string[]> = {
      ...answers,
      [item.question]: selectedLabels,
    };
    if (index + 1 < request.questions.length) {
      setAnswers(nextAnswers);
      setMultiSelected([]);
      setIndex(index + 1);
    } else {
      onAnswer({
        request_id: request.request_id,
        answers: nextAnswers,
      });
    }
  };

  const handleOptionClick = (opt: QuestionOption) => {
    if (item.multi_select) {
      setMultiSelected((prev) =>
        prev.includes(opt.label) ? prev.filter((l) => l !== opt.label) : [...prev, opt.label],
      );
      return;
    }
    commitAnswer([opt.label]);
  };

  const handleConfirmMulti = () => {
    if (multiSelected.length === 0) return;
    const ordered = item.options
      .map((o) => o.label)
      .filter((label) => multiSelected.includes(label));
    commitAnswer(ordered);
  };

  // Number key quick-selection (1-4) + Enter confirm for multi-select.
  useEffect(() => {
    if (!present || !item) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.target instanceof HTMLInputElement || ev.target instanceof HTMLTextAreaElement) {
        return;
      }
      const digit = Number.parseInt(ev.key, 10);
      if (digit >= 1 && digit <= item.options.length) {
        ev.preventDefault();
        handleOptionClick(item.options[digit - 1]);
      } else if (ev.key === 'Enter' && item.multi_select && multiSelected.length > 0) {
        ev.preventDefault();
        handleConfirmMulti();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  });

  if (!item) return null;

  const gridClass =
    item.options.length <= 3
      ? 'grid grid-cols-3 gap-2'
      : 'grid grid-cols-2 gap-2';

  return (
    <div className="flex flex-col h-full w-full px-4 py-3 gap-2.5 text-start">
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <HelpCircle className="w-4 h-4 text-pink-400 shrink-0" />
          <AgentBrandIcon agentId={request.agent_id} size={15} />
          <span className="text-[13.5px] font-semibold text-white/90 truncate">
            {t('question.asking', { agent: agentName })}
          </span>
          {item.header && (
            <span className="px-2 py-0.5 rounded-full text-[11.5px] font-bold bg-pink-500/20 text-pink-300 shrink-0">
              {item.header}
            </span>
          )}
          <div className="flex items-center gap-1.5 text-[12px] text-white/50 truncate">
            {projectName && <span className="truncate">{projectName}</span>}
            {request.questions.length > 1 && (
              <span className="tabular-nums">
                {t('question.step_counter', {
                  current: index + 1,
                  total: request.questions.length,
                })}
              </span>
            )}
            {item.multi_select && <span>{t('question.multi_select')}</span>}
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {item.multi_select && (
            <button
              type="button"
              disabled={multiSelected.length === 0}
              onClick={handleConfirmMulti}
              className={`px-3 py-1 rounded-full text-[12.5px] font-bold transition-colors ${
                multiSelected.length === 0
                  ? 'bg-pink-500/30 text-white/50 cursor-not-allowed'
                  : 'bg-pink-400 hover:bg-pink-300 text-slate-950'
              }`}
            >
              {multiSelected.length === 0
                ? t('question.select_at_least_one')
                : t('question.confirm_count', { count: multiSelected.length })}
            </button>
          )}
          <button
            type="button"
            onClick={onDeferToTerminal}
            aria-label={t('question.defer_aria')}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[12px] font-semibold bg-white/10 hover:bg-white/18 text-white/75 hover:text-white transition-colors"
          >
            <span>{t('question.defer_to_terminal')}</span>
            <ArrowUpRight className="w-3 h-3" />
          </button>
        </div>
      </div>

      <p className="text-[15px] font-semibold text-white leading-snug line-clamp-2 shrink-0">
        {item.question}
      </p>

      <div className={`flex-1 min-h-0 ${gridClass}`}>
        {item.options.map((opt, idx) => {
          const isSelected = multiSelected.includes(opt.label);
          return (
            <button
              key={opt.label}
              type="button"
              onClick={() => handleOptionClick(opt)}
              title={opt.description ?? opt.label}
              className={`flex flex-col items-start justify-start gap-1 rounded-xl px-3 py-2 text-start transition-all border ${
                isSelected
                  ? 'bg-pink-500/22 border-pink-400/70'
                  : 'bg-white/[0.07] hover:bg-white/[0.14] border-white/10 hover:border-white/20'
              }`}
            >
              <div className="flex items-center justify-between gap-1.5 w-full">
                <div className="flex items-center gap-1.5 min-w-0">
                  {item.multi_select &&
                    (isSelected ? (
                      <CheckSquare className="w-3.5 h-3.5 text-pink-400 shrink-0" />
                    ) : (
                      <Square className="w-3.5 h-3.5 text-white/45 shrink-0" />
                    ))}
                  <span className="text-[13.5px] font-bold text-white truncate">{opt.label}</span>
                </div>
                <span className="text-[11px] font-mono text-white/40 px-1.5 py-0.5 rounded bg-white/8 shrink-0">
                  {t('question.option_shortcut', { index: idx + 1 })}
                </span>
              </div>
              {opt.description && (
                <span className="text-[12px] text-white/60 leading-snug line-clamp-2">
                  {opt.description}
                </span>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}
