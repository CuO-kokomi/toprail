import type { ComponentType } from 'react';
import type { WidgetId } from '@/types/protocol';
import { AgentStatusWidget, type WidgetChromeProps } from '@/widgets/AgentStatusWidget';
import { ClipboardWidget } from '@/widgets/ClipboardWidget';
import { DockerWidget } from '@/widgets/DockerWidget';
import { FocusTimerWidget } from '@/widgets/FocusTimerWidget';
import { GitStatusWidget } from '@/widgets/GitStatusWidget';
import { PortMonitorWidget } from '@/widgets/PortMonitorWidget';
import { QuickLaunchWidget } from '@/widgets/QuickLaunchWidget';
import { SessionHistoryWidget } from '@/widgets/SessionHistoryWidget';
import { SystemStatsWidget } from '@/widgets/SystemStatsWidget';
import { TranslatorWidget } from '@/widgets/TranslatorWidget';
import { UsageCostWidget } from '@/widgets/UsageCostWidget';

export const WIDGET_COMPONENTS: Record<WidgetId, ComponentType<WidgetChromeProps>> = {
  agent_status: AgentStatusWidget,
  usage_cost: UsageCostWidget,
  session_history: SessionHistoryWidget,
  git_status: GitStatusWidget,
  system_stats: SystemStatsWidget,
  port_monitor: PortMonitorWidget,
  docker: DockerWidget,
  focus_timer: FocusTimerWidget,
  clipboard: ClipboardWidget,
  translator: TranslatorWidget,
  quick_launch: QuickLaunchWidget,
};
