import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';

export { isTauriRuntime };

export const toprailIpc = {
  getAppSettings: () => tauriBridge.getAppSettings(),
  updateAppSettings: tauriBridge.updateAppSettings,
  getAgentDescriptors: () => tauriBridge.getAgentDescriptors(),
  getFleetState: () => tauriBridge.getFleetState(),
  getCostSummary: () => tauriBridge.getCostSummary(),
  getWindowingCapability: () => tauriBridge.getWindowingCapability(),
  updateActiveRect: tauriBridge.setActiveRect,
  resolveApproval: tauriBridge.resolveApproval,
  answerQuestion: tauriBridge.answerQuestion,
  searchSessions: tauriBridge.searchSessions,
  getFocusTimerState: () => tauriBridge.getFocusTimerState(),
  getClipboardState: () => tauriBridge.getClipboardState(),
  toggleOverlayWindow: (visible: boolean) => tauriBridge.toggleOverlayWindow(visible),
};
