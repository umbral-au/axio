//! A name identifies an event without interpreting its fields. Keep the
//! original word when a newer sender has introduced an event.

/// Older records identified this notice by its text alone.
pub const MORE_WARNINGS: &str = "Codex sent more warnings.";

macro_rules! events {
    ($($name:ident => $word:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum EventName<'a> {
            $($name,)+
            Unknown(&'a str),
        }

        impl<'a> EventName<'a> {
            pub fn parse(word: &'a str) -> Self {
                match word {
                    $($word => Self::$name,)+
                    other => Self::Unknown(other),
                }
            }

            pub fn name(self) -> &'a str {
                match self {
                    $(Self::$name => $word,)+
                    Self::Unknown(word) => word,
                }
            }
        }
    };
}

events! {
    TurnStarted => "turn.started",
    StepStarted => "step.started",
    ItemStarted => "item.started",
    ItemUpdated => "item.updated",
    ItemDelta => "item.delta",
    ItemCompleted => "item.completed",
    StepUsage => "step.usage",
    StepRetrying => "step.retrying",
    TurnEnded => "turn.ended",
    Result => "result",
    Settings => "settings",
    Instructions => "instructions",
    ResumeFiles => "resume.files",
    CompactionStarted => "compaction.started",
    CompactionCompleted => "compaction.completed",
    ToolRefused => "tool.refused",
    DesktopReview => "desktop.review",
    DesktopQuestion => "desktop.question",
    RequestWithdrawn => "request.withdrawn",
    AgentStarting => "agent.starting",
    AgentReady => "agent.ready",
    AgentCan => "agent.can",
    AgentPlan => "agent.plan",
    AgentWaiting => "agent.waiting",
    AgentUsage => "agent.usage",
    AgentLimit => "agent.limit",
    AgentNotice => "agent.notice",
    AgentDelivery => "agent.delivery",
}
