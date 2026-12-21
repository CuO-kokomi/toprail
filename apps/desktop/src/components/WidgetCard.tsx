import type { PointerEvent as ReactPointerEvent, ReactNode } from 'react';
import { Trash2, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { WidgetId } from '@/types/protocol';

export type TitleAlignment = 'left' | 'center' | 'right';

export interface WidgetChromeProps {
  widgetId?: WidgetId;
  titleAlignment?: TitleAlignment;
  isDragging?: boolean;
  isRemoveReady?: boolean;
  canRemove?: boolean;
  onRemove?: () => void;
  onPointerDown?: (e: ReactPointerEvent<HTMLElement>) => void;
}

interface WidgetCardProps extends WidgetChromeProps {
  title: string;
  icon?: ReactNode;
  headerRight?: ReactNode;
  children: ReactNode;
  className?: string;
}

export function WidgetCard({
  widgetId,
  title,
  icon,
  headerRight,
  children,
  titleAlignment = 'left',
  isDragging = false,
  isRemoveReady = false,
  canRemove = false,
  onRemove,
  onPointerDown,
  className = '',
}: WidgetCardProps) {
  const { t } = useTranslation();

  const headerControls =
    headerRight || (canRemove && onRemove) ? (
      <div className="flex items-center gap-1 shrink-0">
        {headerRight}
        {canRemove && onRemove && (
          <button
            type="button"
            data-no-drag="true"
            onClick={(e) => {
              e.stopPropagation();
              onRemove();
            }}
            aria-label={t('common.remove_widget', { widget: title })}
            title={t('common.remove_widget', { widget: title })}
            className="opacity-0 group-hover/card:opacity-100 focus:opacity-100 transition-opacity w-4 h-4 rounded-full bg-white/10 hover:bg-rose-500/80 text-white/75 hover:text-white flex items-center justify-center"
          >
            <X className="w-2.5 h-2.5" />
          </button>
        )}
      </div>
    ) : null;

  return (
    <section
      data-widget-id={widgetId}
      data-title-alignment={titleAlignment}
      onPointerDown={onPointerDown}
      className={`group/card relative flex flex-col rounded-[20px] toprail-card px-2.5 pt-1.5 pb-2 w-[170px] h-[160px] shrink-0 select-none transition-[transform,opacity,background-color] duration-150 overflow-hidden ${
        onPointerDown ? 'cursor-grab active:cursor-grabbing' : ''
      } ${
        isDragging
          ? isRemoveReady
            ? 'opacity-25 scale-[0.88]'
            : 'opacity-45 scale-[0.95]'
          : 'opacity-100 scale-100'
      } ${className}`}
    >
      {titleAlignment === 'center' && !headerControls ? (
        <header className="flex items-center justify-center gap-1 mb-1 shrink-0 min-h-[16px]">
          <div className="flex items-center justify-center gap-1 min-w-0 max-w-full">
            {icon && <span className="shrink-0 flex items-center">{icon}</span>}
            <h2
              data-widget-title="true"
              className="text-[13px] font-semibold tracking-tight text-white/76 truncate text-center leading-tight"
            >
              {title}
            </h2>
          </div>
        </header>
      ) : titleAlignment === 'center' ? (
        <header className="flex items-center justify-between gap-1.5 mb-1 shrink-0 min-h-[16px]">
          <div className="flex items-center gap-1 min-w-0">
            {icon && <span className="shrink-0 flex items-center">{icon}</span>}
            <h2
              data-widget-title="true"
              className="text-[13px] font-semibold tracking-tight text-white/76 truncate leading-tight"
            >
              {title}
            </h2>
          </div>
          {headerControls}
        </header>
      ) : (
        <header
          className={`flex items-center justify-between gap-1.5 mb-1 shrink-0 min-h-[16px] ${
            titleAlignment === 'right' ? 'flex-row-reverse' : 'flex-row'
          }`}
        >
          <div
            className={`flex items-center gap-1 min-w-0 ${
              titleAlignment === 'right' ? 'flex-row-reverse text-right' : 'flex-row text-left'
            }`}
          >
            {icon && <span className="shrink-0 flex items-center">{icon}</span>}
            <h2
              data-widget-title="true"
              className="text-[13px] font-semibold tracking-tight text-white/76 truncate leading-tight"
            >
              {title}
            </h2>
          </div>

          {headerControls}
        </header>
      )}

      <div className="flex-1 min-h-0 w-full min-w-0 flex flex-col">{children}</div>

      {isDragging && isRemoveReady && (
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 rounded-[20px] ring-2 ring-inset ring-rose-500/75 bg-rose-500/10 flex items-center justify-center z-20"
        >
          <Trash2 className="w-5 h-5 text-rose-400" />
        </div>
      )}
    </section>
  );
}
