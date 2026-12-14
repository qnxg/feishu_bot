pub mod card;
pub mod commands;
pub mod config;
pub mod image;
pub mod interaction;
pub mod service;
pub mod storage;
pub mod yqwork;

use std::sync::Arc;

use bot_core::plugin::{Plugin, PluginRegistrar};

use crate::service::FeedbackService;

pub struct FeedbackManagerPlugin {
    service: Arc<FeedbackService>,
}

impl FeedbackManagerPlugin {
    pub fn new(service: Arc<FeedbackService>) -> Self {
        FeedbackManagerPlugin { service }
    }
}

impl Plugin for FeedbackManagerPlugin {
    fn id(&self) -> &'static str {
        "feedback_manager"
    }

    fn register(&self, registrar: &mut PluginRegistrar<'_>) -> anyhow::Result<()> {
        commands::register_commands(registrar.commands, self.id(), Arc::clone(&self.service))?;

        interaction::register_card_actions(
            registrar.card_actions,
            self.id(),
            Arc::clone(&self.service),
        )?;

        Ok(())
    }
}
