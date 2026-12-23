import { useState } from 'react';
import {
  Activity,
  Check,
  Code2,
  Folder,
  FolderCode,
  Globe,
  Link2,
  Pencil,
  Plus,
  Rocket,
  Terminal,
  Trash2,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { QuickLaunchSlot } from '@/types/protocol';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

const ACCENT_CLASSES: Record<string, string> = {
  emerald: 'text-emerald-400',
  teal: 'text-teal-300',
  sky: 'text-sky-400',
  blue: 'text-blue-400',
  violet: 'text-violet-400',
  amber: 'text-amber-300',
  rose: 'text-rose-400',
};

function SlotIcon({ iconKey, accent }: { iconKey: string; accent: string }) {
  const cls = `w-3.5 h-3.5 shrink-0 ${ACCENT_CLASSES[accent] ?? 'text-emerald-400'}`;
  switch (iconKey) {
    case 'terminal':
      return <Terminal className={cls} />;
    case 'folder_code':
      return <FolderCode className={cls} />;
    case 'globe':
      return <Globe className={cls} />;
    case 'folder':
      return <Folder className={cls} />;
    case 'activity':
      return <Activity className={cls} />;
    case 'editor':
      return <Code2 className={cls} />;
    case 'link':
      return <Link2 className={cls} />;
    default:
      return <Rocket className={cls} />;
  }
}

export function QuickLaunchWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const { quickLaunchSlots, saveQuickLaunchSlots, launchQuickSlot } = useHudStore();

  const [editing, setEditing] = useState(false);
  const [draftUrl, setDraftUrl] = useState('');
  const [picking, setPicking] = useState(false);

  const slotLabel = (slot: QuickLaunchSlot): string => {
    if (slot.label && slot.label.trim().length > 0) return slot.label;
    if (slot.target.kind === 'builtin_role') {
      return t(`quick_launch.roles.${slot.target.role}`);
    }
    if (slot.target.kind === 'active_agent_cwd') {
      return t('quick_launch.active_cwd');
    }
    if (slot.target.kind === 'url') {
      return slot.target.url.replace(/^https?:\/\//, '');
    }
    if (slot.target.kind === 'app') {
      return slot.target.path_or_id;
    }
    return slot.target.path;
  };

  const handleRemoveSlot = (id: string) => {
    if (quickLaunchSlots.length <= 1) return;
    void saveQuickLaunchSlots(quickLaunchSlots.filter((s) => s.id !== id));
  };

  const handlePickNative = async (kind: 'app' | 'folder') => {
    if (picking || quickLaunchSlots.length >= 8) return;
    setPicking(true);
    try {
      const picked = await tauriBridge.pickQuickLaunchTarget(kind);
      if (!picked) return;
      const cleaned = picked.replace(/[\\/]+$/, '');
      const baseName =
        cleaned
          .split(/[\\/]/)
          .pop()
          ?.replace(/\.(app|exe|lnk)$/i, '') || cleaned;
      const nextSlot: QuickLaunchSlot =
        kind === 'folder'
          ? {
              id: `ql-${Date.now()}`,
              label: baseName,
              icon_key: 'folder',
              accent_token: 'sky',
              target: { kind: 'project_dir', path: cleaned, open_with: null },
            }
          : {
              id: `ql-${Date.now()}`,
              label: baseName,
              icon_key: 'rocket',
              accent_token: 'violet',
              target: { kind: 'app', path_or_id: cleaned, args: [] },
            };
      void saveQuickLaunchSlots([...quickLaunchSlots, nextSlot]);
    } finally {
      setPicking(false);
    }
  };

  const handleAddSlot = () => {
    if (quickLaunchSlots.length >= 8) return;
    const rawTarget = draftUrl.trim();
    if (!rawTarget) return;

    let nextSlot: QuickLaunchSlot;
    const isExplicitUrl = /^(https?|vscode|cursor|zed):\/\//i.test(rawTarget);
    const isBareDomain =
      !rawTarget.includes(' ') &&
      !rawTarget.startsWith('/') &&
      !rawTarget.startsWith('~') &&
      /^[a-zA-Z0-9-]+(\.[a-zA-Z]{2,})(\/.*)?$/.test(rawTarget) &&
      !/\.(app|exe|lnk)$/i.test(rawTarget);
    const isDirPath =
      /^(\/|~\/|~|[a-zA-Z]:[\\/])/.test(rawTarget) && !/\.(app|exe)$/i.test(rawTarget);

    if (isExplicitUrl || isBareDomain) {
      const normalizedUrl = isExplicitUrl ? rawTarget : `https://${rawTarget}`;
      const derivedLabel = normalizedUrl.replace(/^https?:\/\//i, '').split('/')[0];
      nextSlot = {
        id: `ql-${Date.now()}`,
        label: derivedLabel,
        icon_key: 'link',
        accent_token: 'amber',
        target: { kind: 'url', url: normalizedUrl },
      };
    } else if (isDirPath) {
      const baseName = rawTarget.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || rawTarget;
      nextSlot = {
        id: `ql-${Date.now()}`,
        label: baseName,
        icon_key: 'folder',
        accent_token: 'sky',
        target: { kind: 'project_dir', path: rawTarget, open_with: null },
      };
    } else {
      const baseName = rawTarget
        .replace(/[\\/]+$/, '')
        .split(/[\\/]/)
        .pop()
        ?.replace(/\.(app|exe)$/i, '');
      nextSlot = {
        id: `ql-${Date.now()}`,
        label: baseName || rawTarget,
        icon_key: 'rocket',
        accent_token: 'violet',
        target: { kind: 'app', path_or_id: rawTarget, args: [] },
      };
    }

    void saveQuickLaunchSlots([...quickLaunchSlots, nextSlot]);
    setDraftUrl('');
  };

  const gridCols = quickLaunchSlots.length > 4 ? 'grid-cols-3' : 'grid-cols-2';

  return (
    <WidgetCard
      title={t('widgets.quick_launch')}
      headerRight={
        <button
          type="button"
          data-no-drag="true"
          onClick={() => setEditing((v) => !v)}
          aria-label={editing ? t('common.done') : t('quick_launch.edit_slots')}
          title={editing ? t('common.done') : t('quick_launch.edit_slots')}
          className={`p-0.5 rounded transition-colors ${
            editing ? 'text-emerald-300' : 'text-white/50 hover:text-white'
          }`}
        >
          {editing ? <Check className="w-3 h-3" /> : <Pencil className="w-2.5 h-2.5" />}
        </button>
      }
      {...chrome}
    >
      {editing ? (
        <div className="flex flex-col justify-between h-full gap-1 min-h-0">
          <div className="flex flex-col gap-1 overflow-y-auto toprail-scroll flex-1 pe-0.5">
            {quickLaunchSlots.map((slot) => (
              <div
                key={slot.id}
                className="flex items-center justify-between gap-1.5 rounded-lg toprail-tile px-2 py-0.5"
              >
                <div className="flex items-center gap-1.5 min-w-0">
                  <SlotIcon iconKey={slot.icon_key} accent={slot.accent_token} />
                  <span className="text-[11px] font-medium text-white/85 truncate">
                    {slotLabel(slot)}
                  </span>
                </div>
                <button
                  type="button"
                  data-no-drag="true"
                  disabled={quickLaunchSlots.length <= 1}
                  onClick={() => handleRemoveSlot(slot.id)}
                  aria-label={t('common.remove')}
                  className="p-0.5 text-white/45 hover:text-rose-400 disabled:opacity-25"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              </div>
            ))}
          </div>

          {quickLaunchSlots.length < 8 && (
            <div className="flex flex-col gap-1 shrink-0 pt-0.5 border-t border-white/10">
              <div className="grid grid-cols-2 gap-1">
                <button
                  type="button"
                  data-no-drag="true"
                  disabled={picking}
                  onClick={() => void handlePickNative('app')}
                  className="inline-flex items-center justify-center gap-1 py-0.5 px-1.5 rounded-lg bg-violet-400/20 hover:bg-violet-400/30 text-violet-200 text-[10.5px] font-semibold transition-colors disabled:opacity-45"
                >
                  <Rocket className="w-2.5 h-2.5 shrink-0" />
                  <span className="truncate">{t('quick_launch.pick_app')}</span>
                </button>
                <button
                  type="button"
                  data-no-drag="true"
                  disabled={picking}
                  onClick={() => void handlePickNative('folder')}
                  className="inline-flex items-center justify-center gap-1 py-0.5 px-1.5 rounded-lg bg-sky-400/20 hover:bg-sky-400/30 text-sky-200 text-[10.5px] font-semibold transition-colors disabled:opacity-45"
                >
                  <Folder className="w-2.5 h-2.5 shrink-0" />
                  <span className="truncate">{t('quick_launch.pick_folder')}</span>
                </button>
              </div>
              <div className="flex items-center gap-1">
                <input
                  type="text"
                  data-no-drag="true"
                  value={draftUrl}
                  onChange={(e) => setDraftUrl(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      handleAddSlot();
                    }
                  }}
                  placeholder={t('quick_launch.slot_url_placeholder')}
                  className="flex-1 min-w-0 bg-white/[0.08] border border-white/12 focus:border-white/30 rounded-lg px-1.5 py-0.5 text-[10.5px] text-white placeholder:text-white/45 outline-none"
                />
                <button
                  type="button"
                  data-no-drag="true"
                  disabled={!draftUrl.trim()}
                  onClick={handleAddSlot}
                  aria-label={t('quick_launch.add_slot')}
                  className="w-5 h-5 rounded-lg bg-emerald-400/90 hover:bg-emerald-300 disabled:opacity-35 text-slate-950 flex items-center justify-center shrink-0 transition-colors"
                >
                  <Plus className="w-3 h-3 stroke-[2.8]" />
                </button>
              </div>
            </div>
          )}
        </div>
      ) : (
        <div className={`grid ${gridCols} gap-1.5 flex-1 min-h-0 w-full min-w-0`}>
          {quickLaunchSlots.slice(0, 8).map((slot) => (
            <button
              key={slot.id}
              type="button"
              onClick={() => void launchQuickSlot(slot)}
              title={slotLabel(slot)}
              className="flex flex-col items-center justify-center gap-1 rounded-xl toprail-tile hover:bg-white/[0.14] px-1.5 py-1 transition-colors min-w-0 w-full overflow-hidden"
            >
              <SlotIcon iconKey={slot.icon_key} accent={slot.accent_token} />
              <span className="w-full text-center text-[10.5px] font-semibold text-white/75 truncate">
                {slotLabel(slot)}
              </span>
            </button>
          ))}
        </div>
      )}
    </WidgetCard>
  );
}
