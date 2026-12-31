//! The model and the reasoning level of the next request.

use std::path::PathBuf;

use axio_engine::provider::{self, Provider};
use axio_engine::reasoning::{self, View};
use axio_settings::settings::{self, Layer};
use axio_term::Notice;

use crate::backend::{Backend, NO_MODEL, setup};
use crate::pickers::Picker;
use crate::worker::Job;
use crate::{Session, models};

impl Session {
    /// The reasoning level of the provider that runs the next request.
    pub(crate) fn view(&self) -> Option<View> {
        match &self.backend {
            Backend::Ready(model) | Backend::Closing { next: model, .. } => {
                Some(View::of(&model.provider))
            }
            Backend::Started { .. } => self.reasoning.clone(),
            Backend::None | Backend::Broken(_) => None,
        }
    }

    /// Shows the reasoning level for `/reasoning`, or changes it from the
    /// next request for `/reasoning LEVEL`.
    pub(crate) fn reason(&mut self, text: &str, level: &str) {
        let Some(view) = self.view() else {
            let problem = match &self.backend {
                Backend::Broken(problem) => problem.clone(),
                _ => crate::launcher::hint(NO_MODEL).into_owned(),
            };
            self.control.editor_mut().set_text(text);
            self.transcript.notice(Notice::Info, &problem);
            return;
        };
        if level.is_empty() {
            self.transcript.notice(Notice::Info, &view.status());
            return;
        }
        let Some(level) = reasoning::parse(level) else {
            self.control.editor_mut().set_text(text);
            self.transcript.notice(
                Notice::Failure,
                &format!("/reasoning takes a level: {}.", reasoning::choices()),
            );
            return;
        };
        match &mut self.backend {
            Backend::Ready(model) | Backend::Closing { next: model, .. } => {
                model.provider.set_reasoning(level);
            }
            Backend::Started { jobs, .. } => {
                let _ = jobs.send(Job::Reasoning(level));
            }
            Backend::None | Backend::Broken(_) => {}
        }
        let next = view.with(level);
        self.transcript.notice(Notice::Info, &next.changed());
        self.reasoning = Some(next);
    }

    /// The model the next request goes to, as the model setting names it.
    pub(crate) fn current_model(&self) -> Option<String> {
        match &self.backend {
            Backend::Ready(model) | Backend::Closing { next: model, .. } => model.provider.spec(),
            Backend::Started { .. } => self.running_model.clone(),
            Backend::None | Backend::Broken(_) => None,
        }
    }

    /// Opens the model picker for `/model`, or chooses the model `rest`
    /// names for `/model ID`, keeping the draft when it cannot.
    pub(crate) fn model_command(&mut self, rest: &str, text: &str, browse: bool) {
        if provider::scripted() {
            self.transcript.notice(
                Notice::Info,
                "The development script answers every request, so the model cannot change.",
            );
            return;
        }
        let mut signed_out = false;
        let rows = provider::catalogue().map(|catalogue| {
            let mut rows = axio_engine::models::rows(
                &catalogue.models,
                &self.settings.endpoints(),
                &provider::key_variable,
                &provider::is_set,
                &|name| (browse || rest.is_empty()) && provider::has_saved_key(name),
            );
            // A provider-qualified model resolves without the catalogue.
            if browse || !rest.contains(':') {
                signed_out = axio_engine::models::add_plan(&mut rows);
            }
            rows
        });
        let rows = match rows {
            Ok(rows) => rows,
            Err(problem) => {
                if text.is_empty() {
                    self.transcript.notice(Notice::Failure, &problem);
                } else {
                    self.refuse(text, Notice::Failure, &problem);
                }
                return;
            }
        };
        if browse || rest.is_empty() {
            let mut rows = rows;
            let missing = self.missing_model().map(|r| r.spec());
            if let Some(spec) = &missing {
                axio_engine::models::with_active(&mut rows, spec);
            }
            if signed_out && rows.iter().all(|row| row.provider != "chatgpt") {
                rows.push(models::sign_in());
            }
            let mut picker = models::Picker::new(rows, self.current_model());
            if rest.is_empty()
                && let Some(spec) = missing
            {
                picker.suggest(&spec);
            }
            if browse && !picker.providers(rest) {
                self.refuse(
                    text,
                    Notice::Failure,
                    "Unknown provider. Open /provider to see the available providers.",
                );
                return;
            }
            self.picker = Some(Picker::Models(Box::new(picker)));
            self.control.open_picker();
            return;
        }
        let endpoints = self.settings.endpoints();
        let names: Vec<&str> = endpoints
            .iter()
            .map(|endpoint| endpoint.name.as_str())
            .collect();
        match models::resolve(&rows, rest, &names) {
            Ok(spec) => {
                if !self.use_model(&spec, false) {
                    self.control.editor_mut().set_text(text);
                }
            }
            Err(why) => self.refuse(text, Notice::Failure, &why),
        }
    }

    /// Sends the next requests to the model `spec` names, for the rest of
    /// this session, and with `save` also saves it as the default model in
    /// the user's settings. Nothing is sent now. The conversation, its
    /// session log and the reasoning level asked for carry on. A model that
    /// cannot be used, such as one whose key is missing, changes nothing;
    /// returns whether the model changed.
    pub(crate) fn use_model(&mut self, spec: &str, save: bool) -> bool {
        if let Backend::Broken(problem) = &self.backend {
            let problem = problem.clone();
            self.transcript.notice(Notice::Failure, &problem);
            return false;
        }
        let stays = self
            .current_model()
            .map_or(String::new(), |model| format!(" The model stays {model}."));
        let chosen = self
            .settings
            .with(settings::Entry::model(spec, Layer::Flag));
        let mut provider = match provider::choose(&chosen) {
            Ok(provider) => provider,
            Err(problem) => {
                self.transcript
                    .notice(Notice::Failure, &format!("{problem}{stays}"));
                return false;
            }
        };
        // A level chosen with /reasoning holds for the new model too.
        if let Some(view) = self.view() {
            provider.set_reasoning(view.requested());
        }
        let view = View::of(&provider);
        let named = provider.spec().unwrap_or_else(|| spec.to_owned());
        let unknown = provider.known().is_none() && !matches!(provider, Provider::Chat { .. });
        let threshold_setting = provider.threshold_setting(&chosen);
        match &mut self.backend {
            Backend::Ready(model) | Backend::Closing { next: model, .. } => {
                model.provider = provider;
                model.threshold_setting = threshold_setting;
            }
            Backend::Started { jobs, .. } => {
                let _ = jobs.send(Job::Model {
                    provider: Box::new(provider),
                    threshold_setting,
                });
                self.running_model = Some(named.clone());
                self.reasoning = Some(view.clone());
            }
            Backend::None => match setup(
                &self.start,
                &chosen,
                &mut self.transcript,
                &mut self.prompts,
                &mut self.session_id,
                &mut self.elsewhere,
            ) {
                Ok(backend) => {
                    self.backend = backend;
                    self.welcome();
                }
                Err((_, problem)) => {
                    self.transcript.notice(Notice::Failure, &problem);
                    return false;
                }
            },
            Backend::Broken(_) => unreachable!("refused above"),
        }
        self.status.context = None;
        self.settings = chosen;
        let mut said = format!("Model: {named} from the next request");
        let saved = save.then(|| self.save_model(&named));
        match &saved {
            Some(Ok(path)) => {
                said.push_str(&format!(
                    ". Saved it as your default model in {}.",
                    path.display()
                ));
            }
            _ => said.push_str(", for this session only. Nothing was sent."),
        }
        self.transcript.notice(Notice::Info, &said);
        match saved {
            Some(Err(problem)) => {
                self.transcript.notice(
                    Notice::Failure,
                    &format!(
                        "Could not save the default model: {problem}. The choice holds for \
                         this session only."
                    ),
                );
            }
            Some(Ok(_)) => {
                if let Some(overrides) = self.overrides() {
                    self.transcript.notice(Notice::Info, &overrides);
                }
            }
            None => {}
        }
        if unknown && let Some(notice) = models::registry_notice(&named) {
            self.transcript.notice(Notice::Info, &notice);
        }
        if let Some(notice) = view.notice() {
            self.transcript.notice(Notice::Info, &notice);
        }
        true
    }

    /// Saves `spec` as the model setting in the user's settings file.
    fn save_model(&self, spec: &str) -> Result<PathBuf, String> {
        let config = self
            .start
            .places
            .config
            .as_deref()
            .ok_or("there is no configuration folder")?;
        settings::save_model(config, spec).map_err(|error| error.to_string())
    }

    /// What still chooses the model over a saved default when Axio starts
    /// here again: the model variable or a trusted project's settings.
    fn overrides(&self) -> Option<String> {
        let entry = self.settings.all("model").into_iter().rev().find(|entry| {
            matches!(
                entry.layer,
                Layer::Environment | Layer::Project | Layer::Local
            )
        })?;
        Some(match (&entry.layer, &entry.file) {
            (Layer::Environment, _) => format!(
                "{} is set, so it still chooses the model while it is.",
                axio_settings::MODEL_VARIABLE
            ),
            (_, Some(file)) => {
                format!(
                    "{file} chooses the model in this folder, so the default applies elsewhere."
                )
            }
            (_, None) => "This folder's settings still choose the model here.".into(),
        })
    }
}
