//! What goes to an agent.

/// What an agent may do in a turn. There is no value for work without
/// limits: when the person wants no questions, the app answers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Look, and change nothing. A driver allows no request in it, even if
    /// told to.
    Read,
    /// Ask before each change that the agent's own settings do not allow
    /// already.
    Review,
    /// Change files in the folder without a question. What the agent asks
    /// for beyond that, the app answers without showing it. An agent that
    /// [`acts_unasked`](crate::Agent::acts_unasked) goes on when nobody
    /// answers, so the caller must end its turn when the person's window is
    /// gone, unless the person chose to let it work on.
    Alone,
}

/// [`Event::Delivery`](crate::Event::Delivery) says what came of each
/// message in [`Command::Send`] and [`Command::Steer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Send(Prompt),
    /// Adds to the turn at work.
    Steer {
        /// A UUID that was never used before.
        id: String,
        text: String,
        pictures: Vec<Picture>,
    },
    /// Stops the turn. It ends with an
    /// [`Event::TurnEnded`](crate::Event::TurnEnded) of its own, which says
    /// [`Cause::Completed`](crate::Cause::Completed) if it was done before.
    /// An agent that refuses goes on, which a notice tells, and can be asked
    /// again. Without a turn it does nothing.
    Interrupt,
    /// Answers an [`Approval`](crate::Approval). An unknown id does nothing,
    /// so a second answer is never sent.
    Approve {
        id: String,
        answer: Answer,
    },
    /// Answers [`Questions`](crate::Questions), with one reply for each in
    /// their order, or none if the person would rather not say.
    Reply {
        id: String,
        replies: Option<Vec<Reply>>,
    },
    /// Declines what is open and stops a turn at work, then asks for the
    /// agent's input to be closed.
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    /// A UUID that was never used before.
    pub id: String,
    pub text: String,
    pub pictures: Vec<Picture>,
    /// Left to the agent if not given.
    pub model: Option<String>,
    /// Left to the agent if not given.
    pub effort: Option<String>,
    pub access: Access,
    /// What was said before. Given only when the agent lost the
    /// conversation ([`Cause::ConversationLost`](crate::Cause)) and the
    /// person agreed to a new one, which starts without
    /// [`Setup::resume`](crate::Setup::resume). It goes ahead of the text.
    pub earlier: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// Such as `image/png`.
    pub media: String,
    pub base64: String,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}, {} bytes)", self.media, self.base64.len())
    }
}

/// Holds for one request only. That the person allows the same action for
/// the rest of a chat is for the app to remember and never reaches an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Decline {
        /// What to do instead. Passed over by an agent that takes none.
        words: Option<String>,
    },
}

/// The answer to one question: the options by their place, words of the
/// person's own, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub options: Vec<usize>,
    pub text: Option<String>,
}
