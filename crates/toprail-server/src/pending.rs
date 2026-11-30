use std::collections::HashMap;
use std::sync::Mutex;

use tokio::sync::oneshot;
use toprail_core::{ApprovalDecision, ApprovalRequest, QuestionAnswer, QuestionRequest};

/// Coordinates blocking HTTP approval/question hooks with asynchronous UI decisions.
///
/// Dropping or dismissing a pending entry fails open so the user's terminal prompt takes over.
#[derive(Default)]
pub struct PendingBroker {
    approvals: Mutex<HashMap<String, (ApprovalRequest, oneshot::Sender<ApprovalDecision>)>>,
    questions: Mutex<HashMap<String, (QuestionRequest, oneshot::Sender<Option<QuestionAnswer>>)>>,
}

impl PendingBroker {
    pub fn new() -> Self {
        Self::default()
    }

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

    pub fn resolve_approval(&self, request_id: &str, decision: ApprovalDecision) -> bool {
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

    pub fn list_approvals(&self) -> Vec<ApprovalRequest> {
        self.approvals
            .lock()
            .map(|guard| guard.values().map(|(req, _)| req.clone()).collect())
            .unwrap_or_default()
    }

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

    pub fn resolve_question(&self, answer: QuestionAnswer) -> bool {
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

    pub fn list_questions(&self) -> Vec<QuestionRequest> {
        self.questions
            .lock()
            .map(|guard| guard.values().map(|(req, _)| req.clone()).collect())
            .unwrap_or_default()
    }
}
