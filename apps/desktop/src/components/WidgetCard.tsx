import type { ReactNode } from 'react';
import { GripHorizontal, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';

interface WidgetCardProps {
  title: string;
  icon?: ReactNode;
  headerRight?: ReactNode;
  children: ReactNode;
  draggable?: boolean;
  isDragTarget?: boolean;
  canRemove?: boolean;
  onRemove?: () => void;
  onDragStart?: () => void;
  onDragOver?: (e: React.DragEvent) => void;
  onDrop?: () => void;
  onDragEnd?: () => void;
  className?: string;
}

export function WidgetCard({
  title,
  icon,
  headerRight,
  children,
  draggable = false,
  isDragTarget = false,
  canRemove = false,
  onRemove,
  onDragStart,
  onDragOver,
  onDrop,
  onDragEnd,
  className = '',
}: WidgetCardProps) {
  const { t } = useTranslation();

  return (
    <section
      draggable={draggable}
      onDragStart={onDragStart}
      onDragOver={onDragOver}
      onDrop={onDrop}
      onDragEnd={onDragEnd}
      className={`group/card relative flex flex-col rounded-[20px] toprail-card px-3 py-2.5 h-[182px] min-w-[172px] flex-1 basis-[184px] transition-all duration-150 overflow-hidden ${
        isDragTarget ? 'ring-2 ring-[var(--toprail-accent)]/80 scale-[1.01]' : ''
      } ${className}`}
    >
      <header className="flex items-center justify-between gap-1.5 mb-2 shrink-0 min-h-[18px]">
        <div className="flex items-center gap-1.5 min-w-0">
          {draggable && (
            <span
              title={t('common.drag_to_reorder')}
              className="opacity-0 group-hover/card:opacity-60 transition-opacity cursor-grab active:cursor-grabbing text-white/60 -ms-1"
            >
              <GripHorizontal className="w-3 h-3" />
            </span>
          )}
          {icon && <span className="shrink-0 flex items-center">{icon}</span>}
          <h2 className="text-[11.5px] font-semibold tracking-tight text-white/82 truncate text-start">
            {title}
          </h2>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          {headerRight}
          {canRemove && onRemove && (
            <button
              type="button"
              onClick={onRemove}
              aria-label={t('common.remove_widget', { widget: title })}
              title={t('common.remove_widget', { widget: title })}
              className="opacity-0 group-hover/card:opacity-100 focus:opacity-100 transition-opacity w-4 h-4 rounded-full bg-white/10 hover:bg-rose-500/80 text-white/75 hover:text-white flex items-center justify-center"
            >
              <X className="w-2.5 h-2.5" />
            </button>
          )}
        </div>
      </header>

      <div className="flex-1 min-h-0 flex flex-col">{children}</div>
    </section>
  );
}
