import { useState } from 'react';
import { Check, ChevronUp, Folder, PanelLeft, Terminal } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { isHighRiskApproval } from '@/lib/approvalSafety';
import { formatShortcutDisplay } from '@/lib/shortcuts';
import { useHudStore } from '@/stores/hudStore';
import type { AgentSession, ApprovalRequest } from '@/types/protocol';
import './approval.css';

interface Props {
  request: ApprovalRequest;
  session: AgentSession | null;
  contentTop: number;
  onWorkbench: () => void;
  onClose: () => void;
}

export function ApprovalPanel({ request, session, contentTop, onWorkbench, onClose }: Props) {
  const { t } = useTranslation();
  const { fleet, resolvingApprovalId, approvalErrorId, resolveApproval } = useHudStore();
  const [confirmAlways, setConfirmAlways] = useState(false);
  const highRisk = isHighRiskApproval(request);
  const canAlways = request.supports_always_allow && !highRisk;
  const pending = resolvingApprovalId !== null;
  const queued = fleet.pending_approvals.length - 1;
  const project = session?.project_name || t(`agents.${request.agent_id}`, { defaultValue: request.agent_id });
  const title = t('hud.peek_approval', { tool: request.tool_name });
  const persistent = canAlways && confirmAlways;

  return (
    <section className="tr-review" aria-label={t('approval.title')} style={{ paddingTop: contentTop }}>
      <header>
        <div className="tr-review-path">
          <Folder size={14} aria-hidden />
          <b>{project}</b>
          {session?.git_branch && <><span>/</span><span>{session.git_branch}</span></>}
        </div>
        <button type="button" onClick={onWorkbench}>
          <PanelLeft size={14} aria-hidden />{t('overlay.workbench')}
        </button>
        <button type="button" onClick={onClose} aria-label={t('common.close')}>
          <ChevronUp size={16} aria-hidden />
        </button>
      </header>
      <h2>
        <span title={title}>{title}</span>
        {highRisk && <b>{t('approval.high_risk_badge')}</b>}
        {queued > 0 && <small>{t('hud.peek_queued', { count: queued })}</small>}
      </h2>
      <div className="tr-review-summary">
        <Terminal size={15} aria-hidden />
        <code className="toprail-scroll" dir="auto" tabIndex={0}>
          {request.summary || t('approval.awaiting_detail')}
        </code>
      </div>
      {approvalErrorId === request.request_id && <small role="alert">{t('approval.failed')}</small>}
      <footer
        data-confirming-always={persistent}
        onClickCapture={(event) => {
          // A second physical click must not confirm the persistent choice
          // or act on a newly arrived request in the same position.
          if (event.detail > 1) event.stopPropagation();
        }}
      >
        {canAlways && (
          <button
            type="button"
            className="tr-review-always"
            aria-pressed={persistent}
            disabled={pending}
            onClick={() => setConfirmAlways(!persistent)}
          >
            {persistent ? t('common.cancel') : t('approval.always_allow')}
          </button>
        )}
        {!persistent && (
          <button
            type="button"
            disabled={pending}
            title={formatShortcutDisplay('CommandOrControl+Backspace')}
            onClick={() => void resolveApproval(request.request_id, { decision: 'deny', reason: null })}
          >
            {t('approval.deny')}
          </button>
        )}
        <button
          type="button"
          className="tr-review-primary"
          data-persistent={persistent}
          disabled={pending}
          title={persistent ? undefined : formatShortcutDisplay('CommandOrControl+Enter')}
          onClick={() => void resolveApproval(request.request_id, {
            decision: persistent ? 'always_allow' : 'allow',
          })}
        >
          <Check size={15} aria-hidden />
          {persistent ? t('approval.confirm_always') : t('approval.allow_once')}
        </button>
      </footer>
    </section>
  );
}
