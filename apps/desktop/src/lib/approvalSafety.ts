import type { ApprovalRequest } from '@/types/protocol';

const HIGH_RISK_PATTERNS: readonly RegExp[] = [
  /\brm\s+(-[a-zA-Z]*[rf][a-zA-Z]*\s+|--recursive|--force)/i,
  /\bsudo\b/i,
  /\bgit\s+push\b[^\n]*(--force|-f\b|--force-with-lease)/i,
  /\bgit\s+reset\s+--hard\b/i,
  /\bgit\s+clean\s+-[a-zA-Z]*f/i,
  /\bchmod\s+(-R\s+)?777\b/i,
  /\b(mkfs|fdisk|diskutil\s+erase|dd\s+if=)\b/i,
  /\b(drop\s+table|drop\s+database|truncate\s+table)\b/i,
  /\b(shutdown|reboot|halt|poweroff)\b/i,
  />\s*\/dev\/(sd|nvme|disk)/i,
];

/**
 * Returns true if an approval request invokes a destructive or privileged command
 * where "Always Allow" should be disabled and a visual danger cue should be shown.
 */
export function isHighRiskApproval(req: ApprovalRequest | null | undefined): boolean {
  if (!req) return false;
  const haystacks: string[] = [req.tool_name];
  if (req.summary) haystacks.push(req.summary);
  if (req.raw_args && typeof req.raw_args === 'object') {
    try {
      haystacks.push(JSON.stringify(req.raw_args));
    } catch {
      // Ignore non-serializable input.
    }
  }
  const combined = haystacks.join('\n');
  return HIGH_RISK_PATTERNS.some((re) => re.test(combined));
}
