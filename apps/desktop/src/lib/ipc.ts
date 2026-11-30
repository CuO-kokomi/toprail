import { invoke } from '@tauri-apps/api/core';
import type {
  ActiveRect,
  AgentDescriptor,
  AppSettings,
  ApprovalDecision,
  ClipboardState,
  CostSummary,
  FocusTimerState,
  QuestionAnswer,
  SessionFleetState,
  SessionHistoryEntry,
  SessionSearchQuery,
  WindowingCapability,
} from '@/types/protocol';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export const toprailIpc = {
  getAppSettings: () => invoke<AppSettings>('get_app_settings'),
  updateAppSettings: (settings: AppSettings) =>
    invoke<AppSettings>('update_app_settings', { settings }),
  getAgentDescriptors: () => invoke<AgentDescriptor[]>('get_agent_descriptors'),
  getFleetState: () => invoke<SessionFleetState>('get_fleet_state'),
  getCostSummary: () => invoke<CostSummary>('get_cost_summary'),
  getWindowingCapability: () => invoke<WindowingCapability>('get_windowing_capability'),
  updateActiveRect: (rect: ActiveRect) => invoke<void>('update_active_rect', { rect }),
  resolveApproval: (requestId: string, decision: ApprovalDecision) =>
    invoke<boolean>('resolve_approval', { requestId, decision }),
  answerQuestion: (answer: QuestionAnswer) => invoke<boolean>('answer_question', { answer }),
  searchSessions: (query: SessionSearchQuery) =>
    invoke<SessionHistoryEntry[]>('search_sessions', { query }),
  getFocusTimerState: () => invoke<FocusTimerState>('get_focus_timer_state'),
  getClipboardState: () => invoke<ClipboardState>('get_clipboard_state'),
  toggleOverlayWindow: (visible: boolean) => invoke<void>('toggle_overlay_window', { visible }),
};
