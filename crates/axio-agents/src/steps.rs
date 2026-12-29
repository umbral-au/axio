//! The steps at work.

use std::collections::HashMap;

use crate::{Event, Helper, Kind, Output, Raw, Status, Step};

/// Remembers what each step is, so that its end can say it again.
#[derive(Debug, Default)]
pub(crate) struct Steps(HashMap<String, Open>);

#[derive(Debug)]
struct Open {
    step: Step,
    declined: bool,
}

impl Steps {
    /// Begins the step of a command that the person's own settings run
    /// beside the turn. No agent says which command it is.
    pub fn hook(
        &mut self,
        id: &str,
        kind: Kind,
        target: &str,
        from: Option<Helper>,
        out: &mut Output,
    ) {
        let step = Step {
            id: id.into(),
            kind,
            title: Raw::line("Run a hook"),
            target: Some(Raw::line(target)),
            outside: Vec::new(),
            status: Status::Running,
            output: None,
            omitted: 0,
            files: Vec::new(),
            from,
        };
        self.begin(step, out);
    }

    pub fn begin(&mut self, step: Step, out: &mut Output) {
        // The files count once they are changed.
        let shown = Step {
            files: Vec::new(),
            ..step.clone()
        };
        let open = Open {
            step,
            declined: false,
        };
        self.0.insert(open.step.id.clone(), open);
        out.events.push(Event::Step(shown));
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }

    /// The helper that began a step.
    pub fn helper(&self, id: &str) -> Option<&Helper> {
        self.0.get(id)?.step.from.as_ref()
    }

    /// The person said no to it. The agent reports that as a failure.
    pub fn decline(&mut self, id: &str) {
        if let Some(open) = self.0.get_mut(id) {
            open.declined = true;
        }
    }

    /// Ends a step. One that never began is not known to be one.
    pub fn finish(&mut self, id: &str, status: Status, output: Option<&str>, out: &mut Output) {
        let Some(Open {
            mut step, declined, ..
        }) = self.0.remove(id)
        else {
            return;
        };
        step.status = match status {
            Status::Failed if declined => Status::Declined,
            status => status,
        };
        if step.status != Status::Done {
            step.files.clear();
        }
        if let Some(output) = output.filter(|output| !output.is_empty()) {
            let (output, omitted) = Raw::output(output);
            (step.output, step.omitted) = (Some(output), omitted);
        }
        out.events.push(Event::Step(step));
    }
}
