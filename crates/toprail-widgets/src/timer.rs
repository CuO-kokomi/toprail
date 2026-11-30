use toprail_core::{FocusTimerMode, FocusTimerState, PomodoroPhase};

/// Unified Stopwatch + Countdown + Pomodoro state machine.
#[derive(Debug, Default)]
pub struct FocusTimerService {
    state: FocusTimerState,
}

impl FocusTimerService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &FocusTimerState {
        &self.state
    }

    pub fn set_mode(&mut self, mode: FocusTimerMode) {
        self.state.running = false;
        self.state.mode = mode;
        if mode == FocusTimerMode::Pomodoro && self.state.phase == PomodoroPhase::Idle {
            self.state.remaining_secs = self.state.work_duration_secs;
            self.state.target_secs = self.state.work_duration_secs;
        }
    }

    pub fn toggle(&mut self) {
        if self.state.mode == FocusTimerMode::Pomodoro && self.state.phase == PomodoroPhase::Idle {
            self.state.phase = PomodoroPhase::Focus;
            self.state.remaining_secs = self.state.work_duration_secs;
        }
        self.state.running = !self.state.running;
    }

    pub fn reset(&mut self) {
        self.state.running = false;
        self.state.elapsed_secs = 0;
        self.state.phase = PomodoroPhase::Idle;
        self.state.remaining_secs = match self.state.mode {
            FocusTimerMode::Stopwatch => 0,
            FocusTimerMode::Countdown => self.state.target_secs,
            FocusTimerMode::Pomodoro => self.state.work_duration_secs,
        };
    }

    /// Advances the timer by 1 second; returns `true` when a countdown/phase finishes.
    pub fn tick(&mut self) -> bool {
        if !self.state.running {
            return false;
        }
        match self.state.mode {
            FocusTimerMode::Stopwatch => {
                self.state.elapsed_secs = self.state.elapsed_secs.saturating_add(1);
                false
            }
            FocusTimerMode::Countdown => {
                if self.state.remaining_secs > 1 {
                    self.state.remaining_secs -= 1;
                    false
                } else {
                    self.state.remaining_secs = 0;
                    self.state.running = false;
                    true
                }
            }
            FocusTimerMode::Pomodoro => {
                if self.state.remaining_secs > 1 {
                    self.state.remaining_secs -= 1;
                    false
                } else {
                    self.advance_pomodoro_phase();
                    true
                }
            }
        }
    }

    fn advance_pomodoro_phase(&mut self) {
        match self.state.phase {
            PomodoroPhase::Idle | PomodoroPhase::ShortBreak | PomodoroPhase::LongBreak => {
                self.state.phase = PomodoroPhase::Focus;
                self.state.remaining_secs = self.state.work_duration_secs;
            }
            PomodoroPhase::Focus => {
                self.state.completed_pomodoros = self.state.completed_pomodoros.saturating_add(1);
                if self.state.completed_pomodoros % 4 == 0 {
                    self.state.phase = PomodoroPhase::LongBreak;
                    self.state.remaining_secs = self.state.long_break_secs;
                } else {
                    self.state.phase = PomodoroPhase::ShortBreak;
                    self.state.remaining_secs = self.state.short_break_secs;
                }
            }
        }
    }
}
