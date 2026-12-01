use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use tokio::sync::oneshot;
use toprail_core::{
    ApprovalDecision, ApprovalRequest, QuestionAnswer, QuestionRequest, SessionState,
};

type ApprovalEntry = (ApprovalRequest, oneshot::Sender<ApprovalDecision>);
type QuestionEntry = (QuestionRequest, oneshot::Sender<Option<QuestionAnswer>>);

/// Coordinates blocking HTTP approval and interactive question hooks across all
/// supported agents (`ClaudeCode`, `Codex`, `OpenCode`, `GeminiCli`, `Antigravity`, etc.)
/// with asynchronous HUD user decisions.
///
/// Dropping, deferring, timing out, or dismissing a pending entry always fails open
/// (`204 No Content`) so the host agent's terminal prompt can take over safely.
#[derive(Default)]
pub struct PendingBroker {
    approvals: Mutex<HashMap<String, ApprovalEntry>>,
    questions: Mutex<HashMap<String, QuestionEntry>>,
}

impl PendingBroker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a pending tool-approval request and returns the oneshot receiver
    /// awaited by the blocking HTTP handler.
    pub fn enqueue_approval(
        &self,
        request: ApprovalRequest,
    ) -> oneshot::Receiver<ApprovalDecision> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut guard) = self.approvals.lock() {
            guard.insert(request.request_id.clone(), (request, tx));
        }
        rx
    }

    /// Registers a pending approval with an RAII cleanup guard that automatically
    /// removes the entry if the HTTP client disconnects or the future is dropped.
    pub fn enqueue_approval_guarded(
        self: &Arc<Self>,
        request: ApprovalRequest,
    ) -> (oneshot::Receiver<ApprovalDecision>, PendingCleanupGuard) {
        let request_id = request.request_id.clone();
        let rx = self.enqueue_approval(request);
        let guard = PendingCleanupGuard {
            broker: Arc::clone(self),
            request_id,
            is_question: false,
            disarmed: false,
        };
        (rx, guard)
    }

    /// Delivers a user approval decision (`Allow`, `AlwaysAllow`, `Deny`, `DismissToTerminal`).
    pub fn respond_approval(&self, request_id: &str, decision: ApprovalDecision) -> bool {
        let entry = self
            .approvals
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(request_id));
        if let Some((_req, tx)) = entry {
            let _ = tx.send(decision);
            return true;
        }
        false
    }

    /// Alias for [`Self::respond_approval`] preserving Stage 2A / Tauri command compatibility.
    pub fn resolve_approval(&self, request_id: &str, decision: ApprovalDecision) -> bool {
        self.respond_approval(request_id, decision)
    }

    /// Removes a pending approval entry without sending a decision (used on client disconnect).
    pub fn remove_approval(&self, request_id: &str) -> Option<ApprovalRequest> {
        self.approvals
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(request_id))
            .map(|(req, _tx)| req)
    }

    /// Returns all currently pending approvals ordered oldest-first (FIFO).
    pub fn list_approvals(&self) -> Vec<ApprovalRequest> {
        let mut items: Vec<ApprovalRequest> = self
            .approvals
            .lock()
            .map(|guard| guard.values().map(|(req, _)| req.clone()).collect())
            .unwrap_or_default();
        items.sort_by_key(|r| r.created_at);
        items
    }

    /// Registers a pending interactive question batch and returns its oneshot receiver.
    pub fn enqueue_question(
        &self,
        request: QuestionRequest,
    ) -> oneshot::Receiver<Option<QuestionAnswer>> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut guard) = self.questions.lock() {
            guard.insert(request.request_id.clone(), (request, tx));
        }
        rx
    }

    /// Registers a pending question with an RAII cleanup guard that automatically
    /// removes the entry if the HTTP client disconnects or the future is dropped.
    pub fn enqueue_question_guarded(
        self: &Arc<Self>,
        request: QuestionRequest,
    ) -> (
        oneshot::Receiver<Option<QuestionAnswer>>,
        PendingCleanupGuard,
    ) {
        let request_id = request.request_id.clone();
        let rx = self.enqueue_question(request);
        let guard = PendingCleanupGuard {
            broker: Arc::clone(self),
            request_id,
            is_question: true,
            disarmed: false,
        };
        (rx, guard)
    }

    /// Delivers the user's answer to a pending interactive question.
    pub fn answer_question(&self, answer: QuestionAnswer) -> bool {
        let entry = self
            .questions
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(&answer.request_id));
        if let Some((_req, tx)) = entry {
            let _ = tx.send(Some(answer));
            return true;
        }
        false
    }

    /// Alias for [`Self::answer_question`] preserving Stage 2A / Tauri command compatibility.
    pub fn resolve_question(&self, answer: QuestionAnswer) -> bool {
        self.answer_question(answer)
    }

    /// Dismisses a pending question so the hook fails open (`204 No Content`).
    pub fn dismiss_question(&self, request_id: &str) -> bool {
        let entry = self
            .questions
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(request_id));
        if let Some((_req, tx)) = entry {
            let _ = tx.send(None);
            return true;
        }
        false
    }

    /// Removes a pending question entry without sending an answer (used on client disconnect).
    pub fn remove_question(&self, request_id: &str) -> Option<QuestionRequest> {
        self.questions
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(request_id))
            .map(|(req, _tx)| req)
    }

    /// Returns all currently pending questions ordered oldest-first (FIFO).
    pub fn list_questions(&self) -> Vec<QuestionRequest> {
        let mut items: Vec<QuestionRequest> = self
            .questions
            .lock()
            .map(|guard| guard.values().map(|(req, _)| req.clone()).collect())
            .unwrap_or_default();
        items.sort_by_key(|r| r.created_at);
        items
    }

    /// Defers either a pending approval or pending question back to the user's terminal
    /// (causing the blocking HTTP endpoint to return fail-open `204 No Content`).
    pub fn defer_to_terminal(&self, request_id: &str) -> bool {
        if self.respond_approval(request_id, ApprovalDecision::DismissToTerminal) {
            return true;
        }
        self.dismiss_question(request_id)
    }

    /// Auto-dismisses stale pending approvals/questions for `session_id` when a newer
    /// session transition (`updated_at >= request.created_at`) proves the prompt was
    /// already handled directly in the user's terminal or the session moved on.
    pub fn dismiss_handled_elsewhere(
        &self,
        session_id: &str,
        state: &SessionState,
        updated_at: DateTime<Utc>,
    ) -> usize {
        let mut dismissed = 0usize;

        if !matches!(state, SessionState::WaitingApproval) {
            if let Ok(mut guard) = self.approvals.lock() {
                let to_remove: Vec<String> = guard
                    .iter()
                    .filter(|(_, (req, _))| {
                        req.session_id.as_deref() == Some(session_id)
                            && updated_at >= req.created_at
                    })
                    .map(|(id, _)| id.clone())
                    .collect();

                for id in to_remove {
                    if let Some((_req, tx)) = guard.remove(&id) {
                        let _ = tx.send(ApprovalDecision::DismissToTerminal);
                        dismissed += 1;
                    }
                }
            }
        }

        if !matches!(state, SessionState::WaitingAnswer) {
            if let Ok(mut guard) = self.questions.lock() {
                let to_remove: Vec<String> = guard
                    .iter()
                    .filter(|(_, (req, _))| {
                        req.session_id.as_deref() == Some(session_id)
                            && updated_at >= req.created_at
                    })
                    .map(|(id, _)| id.clone())
                    .collect();

                for id in to_remove {
                    if let Some((_req, tx)) = guard.remove(&id) {
                        let _ = tx.send(None);
                        dismissed += 1;
                    }
                }
            }
        }

        dismissed
    }

    /// Releases every pending approval and question with fail-open semantics (used on shutdown).
    pub fn cancel_all(&self) -> usize {
        let mut count = 0usize;
        if let Ok(mut guard) = self.approvals.lock() {
            for (_id, (_req, tx)) in guard.drain() {
                let _ = tx.send(ApprovalDecision::DismissToTerminal);
                count += 1;
            }
        }
        if let Ok(mut guard) = self.questions.lock() {
            for (_id, (_req, tx)) in guard.drain() {
                let _ = tx.send(None);
                count += 1;
            }
        }
        count
    }

    /// Returns `(pending_approvals, pending_questions)` counts.
    pub fn pending_counts(&self) -> (usize, usize) {
        let approvals = self.approvals.lock().map(|g| g.len()).unwrap_or(0);
        let questions = self.questions.lock().map(|g| g.len()).unwrap_or(0);
        (approvals, questions)
    }
}

/// RAII cleanup guard ensuring client disconnects, timeouts, or cancelled futures
/// never leave orphaned approval/question entries behind in [`PendingBroker`].
pub struct PendingCleanupGuard {
    broker: Arc<PendingBroker>,
    request_id: String,
    is_question: bool,
    disarmed: bool,
}

impl PendingCleanupGuard {
    pub fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for PendingCleanupGuard {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        if self.is_question {
            let _ = self.broker.remove_question(&self.request_id);
        } else {
            let _ = self.broker.remove_approval(&self.request_id);
        }
    }
}
