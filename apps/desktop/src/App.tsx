import { hasBlur, hudTheme } from '@/lib/appearance';
import { useEffect, useLayoutEffect, useState } from 'react';
import { DemoPreviewDock } from '@/components/DemoPreviewDock';
import { HudShell } from '@/components/HudShell';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import { useReviews } from '@/stores/reviewStore';
import { useHudStore } from '@/stores/hudStore';
import type { OverlayTab, QuotaFocus } from '@/types/protocol';
import { OverlayShell } from '@/views/OverlayShell';

const OVERLAY_TABS: readonly OverlayTab[] = [
  'sessions',
  'cost',
  'speed',
  'translator',
  'doctor',
  'settings',
  'guide',
  'about',
];

function parseHashRoute(hash: string): { shell: 'hud' | 'overlay'; tab?: OverlayTab } {
  const cleaned = hash.replace(/^#\/?/, '').toLowerCase();
  if (cleaned.startsWith('overlay')) {
    const [, maybeTab] = cleaned.split('/');
    const validTab = OVERLAY_TABS.find((t) => t === maybeTab);
    return { shell: 'overlay', tab: validTab };
  }
  return { shell: 'hud' };
}

export default function App() {
  const {
    settings,
    expanded,
    windowingCapability,
    hydrate,
    tickNow,
    refreshSystemStats,
    applyFleetUpdate,
    applyHudEvent,
    applyCostUpdate,
    applyMonitorUpdate,
    applyClipboardUpdate,
    applyOpenOverlayTab,
    setHovered,
    setOverlayTab,
    applySettingsUpdate,
    applyUpdateStatus,
  } = useHudStore();

  const [route, setRoute] = useState<{ shell: 'hud' | 'overlay'; tab?: OverlayTab }>(() =>
    typeof window !== 'undefined' ? parseHashRoute(window.location.hash) : { shell: 'hud' },
  );

  // Sync window hash changes (#hud, #/hud, #overlay, #/overlay, #/overlay/cost).
  useEffect(() => {
    const onHashChange = () => {
      setRoute(parseHashRoute(window.location.hash));
    };
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, []);

  // Hydrate state + subscribe to Tauri push events.
  useEffect(() => {
    void hydrate();
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void tauriBridge
      .subscribe({
        onFleetUpdated: applyFleetUpdate,
        onHistoryUpdated: () => void useHudStore.getState().refreshRecentSessions(),
        onReviewsUpdated: () => void useReviews.getState().refresh(),
        onPin: ({ id, agent }) => useHudStore.setState({ pinnedSessionId: id, pinnedAgentId: agent }),
        onHudEvent: applyHudEvent,
        onCostUpdated: applyCostUpdate,
        onHoverChanged: (inside) => {
          setHovered(inside);
        },
        onMonitorChanged: applyMonitorUpdate,
        onOpenOverlay: (tab) => {
          setOverlayTab(tab);
        },
        onOpenOverlayTab: (payload) => {
          applyOpenOverlayTab(payload);
        },
        onClipboardUpdated: (clipboard) => {
          applyClipboardUpdate(clipboard);
        },
        onSettingsUpdated: (next) => {
          void applySettingsUpdate(next);
        },
        onUpdateStatus: (status) => {
          applyUpdateStatus(status);
        },
        onHudContextAction: (action) => {
          const store = useHudStore.getState();
          if (action === 'review_question') {
            if (parseHashRoute(window.location.hash).shell === 'hud' && store.fleet.pending_questions.length) {
              store.setInlineMode('question');
            }
          } else if (action === 'review_approval') {
            if (parseHashRoute(window.location.hash).shell === 'hud' && store.fleet.pending_approvals.length) {
              store.setInlineMode('approval');
            }
          } else if (action === 'toggle_lock') {
            const nextLocked = !store.locked;
            store.setLocked(nextLocked);
            if (nextLocked && !store.expanded) {
              store.setExpanded(true);
            }
          } else if (action.startsWith('open_')) {
            const tab = action.slice('open_'.length) as OverlayTab;
            if (OVERLAY_TABS.includes(tab)) {
              void store.openFeatureView(tab, true);
            }
          }
        },
      })
      .then((fn) => {
        if (disposed) return fn();
        unlisten = fn;
        void useReviews.getState().refresh();
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [
    applyClipboardUpdate,
    applyCostUpdate,
    applyFleetUpdate,
    applyHudEvent,
    applyMonitorUpdate,
    applyOpenOverlayTab,
    applySettingsUpdate,
    applyUpdateStatus,
    hydrate,
    setHovered,
    setOverlayTab,
  ]);

  // 1-second clock tick for elapsed tools, prompt-cache TTL bar, relative times, and focus timer.
  useEffect(() => {
    const id = setInterval(() => tickNow(), 1000);
    return () => clearInterval(id);
  }, [tickNow]);

  // 3-second periodic system telemetry refresh.
  useEffect(() => {
    const id = setInterval(() => void refreshSystemStats(), 3000);
    return () => clearInterval(id);
  }, [refreshSystemStats]);

  const activeTheme = hudTheme(settings, route.shell === 'overlay' || expanded);
  const inTauri = isTauriRuntime();
  const isMacPlatform =
    typeof navigator !== 'undefined' &&
    /mac/i.test(navigator.platform || navigator.userAgent);
  const isWindowsPlatform =
    typeof navigator !== 'undefined' &&
    /win/i.test(navigator.platform || navigator.userAgent);
  // macOS (`NSVisualEffectView`) and Windows (`Windows.UI.Composition` `HostBackdropBrush` +
  // `D2D1GaussianBlur` clipped to exact island corners) both composite real GPU-accelerated
  // behind-window blur under the transparent WebView. `clear` and `pure_black` disable native
  // blur on all OSes so `pure_black` stays true glossy OLED black over white windows without washout.
  const usesNativeVibrancy =
    inTauri &&
    hasBlur(activeTheme) &&
    (windowingCapability !== null
      ? windowingCapability === 'mac_os_ns_panel' ||
        windowingCapability === 'windows_win32_topmost'
      : isMacPlatform || isWindowsPlatform);

  // Reflect active glass theme & native behind-window vibrancy on document root for CSS tokens.
  useLayoutEffect(() => {
    document.documentElement.dataset.glassTheme = activeTheme;
    document.documentElement.dataset.nativeVibrancy = usesNativeVibrancy ? 'true' : 'false';
    // With no native blur to hide desktop text, the Windows fallback needs a denser tint than the
    // browser/Linux canvas (see index.css).
    document.documentElement.dataset.platform =
      inTauri && isWindowsPlatform ? 'windows' : 'other';
  }, [inTauri, isWindowsPlatform, activeTheme, usesNativeVibrancy]);

  const switchDemoShell = (shell: 'hud' | 'overlay', tab?: OverlayTab, focus?: QuotaFocus) => {
    if (tab) {
      setOverlayTab(tab, focus);
    }
    setRoute({ shell, tab });
    if (typeof window !== 'undefined') {
      window.location.hash = shell === 'overlay' ? `#/overlay${tab ? `/${tab}` : ''}` : '#/hud';
    }
  };

  return (
    <div
      data-glass-theme={activeTheme}
      data-native-vibrancy={usesNativeVibrancy ? 'true' : 'false'}
      data-platform={inTauri && isWindowsPlatform ? 'windows' : 'other'}
      className={`w-full h-full ${inTauri ? 'bg-transparent' : 'toprail-demo-backdrop'}`}
    >
      {route.shell === 'overlay' ? (
        <OverlayShell
          initialTab={route.tab}
          windowsResize={inTauri && isWindowsPlatform}
          onClosePreview={!inTauri ? () => switchDemoShell('hud') : undefined}
        />
      ) : (
        <HudShell
          onOpenOverlayPreview={!inTauri ? (tab, focus) => switchDemoShell('overlay', tab, focus) : undefined}
        />
      )}

      {!inTauri && (
        <DemoPreviewDock
          previewShell={route.shell}
          onSwitchShell={switchDemoShell}
        />
      )}
    </div>
  );
}
