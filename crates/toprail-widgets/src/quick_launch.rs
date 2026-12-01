use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use toprail_core::{BuiltinAppRole, CoreError, QuickLaunchSlot, QuickLaunchTarget};

/// Maximum number of editable Quick Launch slots permitted in the HUD grid.
pub const MAX_QUICK_LAUNCH_SLOTS: usize = 8;

/// Allowed URL schemes for Quick Launch URL slots (prevents arbitrary command-scheme execution).
pub const ALLOWED_URL_SCHEMES: &[&str] = &["https", "http", "vscode", "cursor", "zed"];

/// Structured validation error for Quick Launch slots and targets (zero localized strings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum QuickLaunchValidationError {
    TooManySlots { max: usize },
    EmptySlotId,
    DuplicateSlotId { id: String },
    DisallowedUrlScheme,
    InvalidUrl,
    InvalidAppTarget,
    InvalidProjectDir,
}

impl From<QuickLaunchValidationError> for CoreError {
    fn from(err: QuickLaunchValidationError) -> Self {
        let detail = match err {
            QuickLaunchValidationError::TooManySlots { max } => {
                format!("quick_launch_max_slots_exceeded:{max}")
            }
            QuickLaunchValidationError::EmptySlotId => "quick_launch_empty_slot_id".into(),
            QuickLaunchValidationError::DuplicateSlotId { id } => {
                format!("quick_launch_duplicate_slot_id:{id}")
            }
            QuickLaunchValidationError::DisallowedUrlScheme => {
                "quick_launch_disallowed_url_scheme".into()
            }
            QuickLaunchValidationError::InvalidUrl => "quick_launch_invalid_url".into(),
            QuickLaunchValidationError::InvalidAppTarget => {
                "quick_launch_invalid_app_target".into()
            }
            QuickLaunchValidationError::InvalidProjectDir => {
                "quick_launch_invalid_project_dir".into()
            }
        };
        CoreError::InvalidConfig { detail }
    }
}

/// Concrete cross-platform action returned after resolving a [`QuickLaunchSlot`] against live context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ResolvedLaunchAction {
    OpenBuiltinRole {
        role: BuiltinAppRole,
    },
    LaunchApp {
        path_or_id: String,
        args: Vec<String>,
    },
    OpenUrl {
        url: String,
    },
    OpenDirectory {
        path: String,
        open_with: Option<BuiltinAppRole>,
    },
}

/// Default cross-platform 4-slot Quick Launch preset (editable up to 8 slots in UI).
pub fn default_quick_launch_slots() -> Vec<QuickLaunchSlot> {
    vec![
        QuickLaunchSlot {
            id: "builtin-terminal".into(),
            label: None,
            icon_key: "terminal".into(),
            accent_token: "accent-emerald".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::Terminal,
            },
        },
        QuickLaunchSlot {
            id: "builtin-browser".into(),
            label: None,
            icon_key: "globe".into(),
            accent_token: "accent-sky".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::Browser,
            },
        },
        QuickLaunchSlot {
            id: "builtin-files".into(),
            label: None,
            icon_key: "folder".into(),
            accent_token: "accent-cyan".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::FileManager,
            },
        },
        QuickLaunchSlot {
            id: "builtin-monitor".into(),
            label: None,
            icon_key: "activity".into(),
            accent_token: "accent-violet".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::SystemMonitor,
            },
        },
    ]
}

/// Validates that `url` uses one of [`ALLOWED_URL_SCHEMES`], contains no control/whitespace
/// injection characters, and has a non-empty authority/body after `scheme://`.
pub fn is_allowed_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }

    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return false;
    };

    if rest.is_empty() {
        return false;
    }

    ALLOWED_URL_SCHEMES
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
}

/// Validates a single [`QuickLaunchTarget`] strictly before persisting or executing it.
pub fn validate_target(target: &QuickLaunchTarget) -> Result<(), QuickLaunchValidationError> {
    match target {
        QuickLaunchTarget::BuiltinRole { .. } | QuickLaunchTarget::ActiveAgentCwd { .. } => Ok(()),
        QuickLaunchTarget::Url { url } => {
            let trimmed = url.trim();
            if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
                return Err(QuickLaunchValidationError::InvalidUrl);
            }
            let Some((scheme, rest)) = trimmed.split_once("://") else {
                return Err(QuickLaunchValidationError::DisallowedUrlScheme);
            };
            if !ALLOWED_URL_SCHEMES
                .iter()
                .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
            {
                return Err(QuickLaunchValidationError::DisallowedUrlScheme);
            }
            if rest.is_empty() {
                return Err(QuickLaunchValidationError::InvalidUrl);
            }
            Ok(())
        }
        QuickLaunchTarget::App { path_or_id, args } => {
            if !is_safe_path_or_id(path_or_id) {
                return Err(QuickLaunchValidationError::InvalidAppTarget);
            }
            if args.iter().any(|arg| arg.contains('\0')) {
                return Err(QuickLaunchValidationError::InvalidAppTarget);
            }
            Ok(())
        }
        QuickLaunchTarget::ProjectDir { path, .. } => {
            if !is_safe_path_or_id(path) {
                return Err(QuickLaunchValidationError::InvalidProjectDir);
            }
            Ok(())
        }
    }
}

/// Validates a single [`QuickLaunchSlot`].
pub fn validate_slot(slot: &QuickLaunchSlot) -> Result<(), QuickLaunchValidationError> {
    if slot.id.trim().is_empty() || slot.id.chars().any(|c| c.is_control()) {
        return Err(QuickLaunchValidationError::EmptySlotId);
    }
    validate_target(&slot.target)
}

/// Validates an entire Quick Launch grid (<= 8 slots, unique IDs, all targets valid).
pub fn validate_slots(slots: &[QuickLaunchSlot]) -> Result<(), QuickLaunchValidationError> {
    if slots.len() > MAX_QUICK_LAUNCH_SLOTS {
        return Err(QuickLaunchValidationError::TooManySlots {
            max: MAX_QUICK_LAUNCH_SLOTS,
        });
    }
    let mut seen = HashSet::new();
    for slot in slots {
        validate_slot(slot)?;
        if !seen.insert(slot.id.as_str()) {
            return Err(QuickLaunchValidationError::DuplicateSlotId {
                id: slot.id.clone(),
            });
        }
    }
    Ok(())
}

/// Editable cross-platform Quick Launch manager holding up to 8 validated slots.
#[derive(Debug, Clone)]
pub struct QuickLaunchService {
    slots: Vec<QuickLaunchSlot>,
}

impl Default for QuickLaunchService {
    fn default() -> Self {
        Self {
            slots: default_quick_launch_slots(),
        }
    }
}

impl QuickLaunchService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_slots(slots: Vec<QuickLaunchSlot>) -> Result<Self, CoreError> {
        validate_slots(&slots)?;
        Ok(Self { slots })
    }

    pub fn slots(&self) -> &[QuickLaunchSlot] {
        &self.slots
    }

    pub fn replace_slots(&mut self, slots: Vec<QuickLaunchSlot>) -> Result<(), CoreError> {
        validate_slots(&slots)?;
        self.slots = slots;
        Ok(())
    }

    pub fn add_slot(&mut self, slot: QuickLaunchSlot) -> Result<(), CoreError> {
        if self.slots.len() >= MAX_QUICK_LAUNCH_SLOTS {
            return Err(QuickLaunchValidationError::TooManySlots {
                max: MAX_QUICK_LAUNCH_SLOTS,
            }
            .into());
        }
        validate_slot(&slot)?;
        if self.slots.iter().any(|s| s.id == slot.id) {
            return Err(QuickLaunchValidationError::DuplicateSlotId { id: slot.id }.into());
        }
        self.slots.push(slot);
        Ok(())
    }

    pub fn update_slot(&mut self, slot: QuickLaunchSlot) -> Result<(), CoreError> {
        validate_slot(&slot)?;
        let Some(existing) = self.slots.iter_mut().find(|s| s.id == slot.id) else {
            return Err(CoreError::NotFound { resource: slot.id });
        };
        *existing = slot;
        Ok(())
    }

    pub fn remove_slot(&mut self, id: &str) -> bool {
        let before = self.slots.len();
        self.slots.retain(|s| s.id != id);
        self.slots.len() != before
    }

    pub fn reorder_slots(&mut self, ordered_ids: &[String]) {
        let mut reordered = Vec::with_capacity(self.slots.len());
        let mut remaining = self.slots.clone();
        for id in ordered_ids {
            if let Some(pos) = remaining.iter().position(|s| &s.id == id) {
                reordered.push(remaining.remove(pos));
            }
        }
        reordered.extend(remaining);
        self.slots = reordered;
    }

    pub fn reset_defaults(&mut self) {
        self.slots = default_quick_launch_slots();
    }

    /// Resolves a slot into a validated [`ResolvedLaunchAction`] ready for `toprail-platform`.
    pub fn resolve_launch(
        &self,
        slot_id: &str,
        active_agent_cwd: Option<&str>,
    ) -> Result<ResolvedLaunchAction, CoreError> {
        let Some(slot) = self.slots.iter().find(|s| s.id == slot_id) else {
            return Err(CoreError::NotFound {
                resource: slot_id.to_string(),
            });
        };
        resolve_slot_target(slot, active_agent_cwd)
    }
}

/// Resolves any validated [`QuickLaunchSlot`] against an optional active agent `cwd`.
pub fn resolve_slot_target(
    slot: &QuickLaunchSlot,
    active_agent_cwd: Option<&str>,
) -> Result<ResolvedLaunchAction, CoreError> {
    validate_slot(slot)?;

    match &slot.target {
        QuickLaunchTarget::BuiltinRole { role } => {
            Ok(ResolvedLaunchAction::OpenBuiltinRole { role: *role })
        }
        QuickLaunchTarget::App { path_or_id, args } => Ok(ResolvedLaunchAction::LaunchApp {
            path_or_id: path_or_id.trim().to_string(),
            args: args.clone(),
        }),
        QuickLaunchTarget::Url { url } => Ok(ResolvedLaunchAction::OpenUrl {
            url: url.trim().to_string(),
        }),
        QuickLaunchTarget::ProjectDir { path, open_with } => {
            Ok(ResolvedLaunchAction::OpenDirectory {
                path: path.trim().to_string(),
                open_with: *open_with,
            })
        }
        QuickLaunchTarget::ActiveAgentCwd { open_with } => {
            let cwd = active_agent_cwd
                .map(str::trim)
                .filter(|c| is_safe_path_or_id(c))
                .ok_or_else(|| CoreError::NotFound {
                    resource: "active_agent_cwd".into(),
                })?;
            Ok(ResolvedLaunchAction::OpenDirectory {
                path: cwd.to_string(),
                open_with: Some(*open_with),
            })
        }
    }
}

fn is_safe_path_or_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && !trimmed.chars().any(|c| c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_slot(id: &str, target: QuickLaunchTarget) -> QuickLaunchSlot {
        QuickLaunchSlot {
            id: id.into(),
            label: Some(id.into()),
            icon_key: "link".into(),
            accent_token: "accent-sky".into(),
            target,
        }
    }

    #[test]
    fn url_scheme_allowlist_accepts_safe_and_rejects_dangerous_schemes() {
        for allowed in [
            "https://github.com/toprail-dev/toprail",
            "HTTP://localhost:3000",
            "vscode://file/Users/dev/project",
            "cursor://file/Users/dev/project",
            "zed://file/Users/dev/project",
        ] {
            assert!(is_allowed_url(allowed), "expected allowed URL: {allowed}");
            assert!(validate_target(&QuickLaunchTarget::Url {
                url: allowed.into()
            })
            .is_ok());
        }

        for blocked in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<script>alert(1)</script>",
            "ssh://evil.example",
            "smb://server/share",
            "cmd://calc",
            "https://",
            "https://example.com/path with spaces",
            "https://example.com\nX-Injected: 1",
            "",
        ] {
            assert!(!is_allowed_url(blocked), "expected blocked URL: {blocked}");
            assert!(validate_target(&QuickLaunchTarget::Url {
                url: blocked.into()
            })
            .is_err());
        }
    }

    #[test]
    fn enforces_max_eight_slots_and_unique_ids() {
        let mut svc = QuickLaunchService::new();
        assert_eq!(svc.slots().len(), 4);

        for i in 5..=8 {
            svc.add_slot(mk_slot(
                &format!("slot-{i}"),
                QuickLaunchTarget::Url {
                    url: format!("https://example.com/{i}"),
                },
            ))
            .unwrap();
        }
        assert_eq!(svc.slots().len(), 8);

        // 9th slot rejected.
        let ninth = svc.add_slot(mk_slot(
            "slot-9",
            QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::Editor,
            },
        ));
        assert!(ninth.is_err());

        // Duplicate ID rejected even when under limit.
        svc.remove_slot("slot-8");
        let dup = svc.add_slot(mk_slot(
            "slot-5",
            QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::Editor,
            },
        ));
        assert!(dup.is_err());
    }

    #[test]
    fn validates_app_project_dir_and_resolves_active_agent_cwd() {
        assert!(validate_target(&QuickLaunchTarget::App {
            path_or_id: "".into(),
            args: vec![],
        })
        .is_err());
        assert!(validate_target(&QuickLaunchTarget::App {
            path_or_id: "code".into(),
            args: vec!["--new-window\0".into()],
        })
        .is_err());
        assert!(validate_target(&QuickLaunchTarget::ProjectDir {
            path: "   ".into(),
            open_with: None,
        })
        .is_err());

        let mut svc = QuickLaunchService::new();
        svc.add_slot(mk_slot(
            "agent-editor",
            QuickLaunchTarget::ActiveAgentCwd {
                open_with: BuiltinAppRole::Editor,
            },
        ))
        .unwrap();

        // Missing active cwd returns NotFound.
        assert!(svc.resolve_launch("agent-editor", None).is_err());

        // Present active cwd resolves cleanly.
        let action = svc
            .resolve_launch("agent-editor", Some("/Users/dev/my-repo"))
            .unwrap();
        assert_eq!(
            action,
            ResolvedLaunchAction::OpenDirectory {
                path: "/Users/dev/my-repo".into(),
                open_with: Some(BuiltinAppRole::Editor),
            }
        );

        // Reordering moves chosen slot to front.
        svc.reorder_slots(&["agent-editor".into()]);
        assert_eq!(svc.slots()[0].id, "agent-editor");
    }
}
