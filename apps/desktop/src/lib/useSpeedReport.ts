import { useEffect, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauriRuntime, tauriBridge } from './tauriBridge';
import type { SpeedRange, SpeedReport } from './speed';

export function useSpeedReport(range: SpeedRange | null) {
  const [result, setResult] = useState<{ range: SpeedRange; report: SpeedReport }>();
  const [failed, setFailed] = useState(false);
  const [loading, setLoading] = useState(true);
  const refresh = useRef<() => void>(() => {});

  useEffect(() => {
    // Quota-only visits never touch request logs.
    if (!range) return;
    let active = true;
    let busy = false;
    const load = async (background = false) => {
      if (!active || busy || (background && document.hidden)) return;
      busy = true;
      try {
        // The native palette can be hidden without unmounting its WebView.
        if (background && isTauriRuntime() && !await getCurrentWindow().isVisible()) return;
        if (!active) return;
        if (!background) setLoading(true);
        const report = await tauriBridge.getTokenSpeeds(range);
        if (active) {
          setResult({ range, report });
          setFailed(false);
        }
      } catch {
        if (active) setFailed(true);
      } finally {
        busy = false;
        if (active) setLoading(false);
      }
    };
    setFailed(false);
    refresh.current = () => void load();
    const onShow = () => void load(true);
    const timer = isTauriRuntime() ? window.setInterval(onShow, range === 'calendar' ? 120000 : 15000) : undefined;
    document.addEventListener('visibilitychange', onShow);
    // Let an immediate unmount (e.g. StrictMode) cancel the initial scan.
    queueMicrotask(() => void load());
    return () => {
      active = false;
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onShow);
    };
  }, [range]);

  const report = result?.range === range ? result.report : undefined;
  return {
    report, refresh,
    loading: !!range && (loading || (!report && !failed)),
    failed: !!range && failed,
  };
}
