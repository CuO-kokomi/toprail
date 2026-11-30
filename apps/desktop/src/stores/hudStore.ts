import { create } from 'zustand';
import { isTauriRuntime, toprailIpc } from '@/lib/ipc';
import type {
  AgentDescriptor,
  AppSettings,
  CostSummary,
  SessionFleetState,
  WindowingCapability,
} from '@/types/protocol';

interface HudStoreState {
  expanded: boolean;
  hovered: boolean;
  settings: AppSettings | null;
  agents: AgentDescriptor[];
  fleet: SessionFleetState;
  costSummary: CostSummary | null;
  windowingCapability: WindowingCapability | null;
  setExpanded: (expanded: boolean) => void;
  setHovered: (hovered: boolean) => void;
  hydrate: () => Promise<void>;
}

const emptyFleet: SessionFleetState = {
  dominant_session_id: null,
  dominant_agent_id: null,
  dominant_state: null,
  sessions: [],
  pending_approvals: [],
  pending_questions: [],
  active_cwd: null,
  updated_at: null,
};

export const useHudStore = create<HudStoreState>((set) => ({
  expanded: false,
  hovered: false,
  settings: null,
  agents: [],
  fleet: emptyFleet,
  costSummary: null,
  windowingCapability: null,

  setExpanded: (expanded) => set({ expanded }),
  setHovered: (hovered) => set({ hovered }),

  hydrate: async () => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const [settings, agents, fleet, costSummary, windowingCapability] = await Promise.all([
        toprailIpc.getAppSettings(),
        toprailIpc.getAgentDescriptors(),
        toprailIpc.getFleetState(),
        toprailIpc.getCostSummary(),
        toprailIpc.getWindowingCapability(),
      ]);
      set({ settings, agents, fleet, costSummary, windowingCapability });
    } catch {
      // Backend may still be initializing during early mount.
    }
  },
}));
