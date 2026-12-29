import { useCallback, useEffect, type MouseEvent } from 'react';
import { emit } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { UpdatePromptModal } from '@/components/UpdatePromptModal';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { OverlayTab } from '@/types/protocol';
import { Workbench } from '@/views/Workbench';

interface OverlayShellProps {
  initialTab?: OverlayTab;
  onClosePreview?: () => void;
}

export function OverlayShell({ initialTab, onClosePreview }: OverlayShellProps) {
  const { overlayTab, setOverlayTab } = useHudStore();

  useEffect(() => {
    if (initialTab && initialTab !== useHudStore.getState().overlayTab) {
      setOverlayTab(initialTab);
    }
  }, [initialTab, setOverlayTab]);

  const handleClose = useCallback(() => {
    if (onClosePreview) {
      onClosePreview();
      return;
    }
    void tauriBridge.toggleOverlayWindow(false);
  }, [onClosePreview]);

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        handleClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleClose]);

  const isPreview = Boolean(onClosePreview);

  const handleReview = async (kind: 'approval' | 'question' = 'approval') => {
    if (isPreview) {
      useHudStore.getState().setInlineMode(kind);
    } else {
      await emit('toprail://hud-context-action', 'review_' + kind);
    }
    handleClose();
  };

  const handleHeaderMouseDown = (ev: MouseEvent<HTMLElement>) => {
    if (ev.button !== 0 || isPreview || !isTauriRuntime()) {
      return;
    }
    const target = ev.target as HTMLElement | null;
    if (target?.closest('button, a, input, textarea, select, label, summary, [contenteditable], [role="button"], [role="switch"], [role="slider"], [data-no-drag="true"]')) {
      return;
    }
    ev.preventDefault();
    void getCurrentWindow().startDragging().catch(() => undefined);
  };

  return (
    <div
      data-preview={isPreview ? 'true' : 'false'}
      className={`toprail-overlay-frame flex w-full h-full items-center justify-center ${isPreview ? 'p-3' : 'p-0'}`}
    >
      <div
        className={`toprail-overlay-shell relative flex flex-col w-full h-full rounded-[24px] toprail-glass overflow-hidden text-white ${
          isPreview ? 'max-w-[820px] max-h-[460px]' : ''
        }`}
      >
        <Workbench
          tab={overlayTab}
          onSelect={setOverlayTab}
          onClose={handleClose}
          onReview={(kind) => void handleReview(kind)}
          onDrag={isPreview ? undefined : handleHeaderMouseDown}
        />

        {/* Update Available Modal (Update Now / Remind Me Later / Skip This Version) */}
        <UpdatePromptModal onDismissOverlay={handleClose} />
      </div>
    </div>
  );
}
