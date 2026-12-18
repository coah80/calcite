use std::rc::Rc;

use super::super::Game;
use super::super::commands::execution::{Callback, Escape};
use super::super::commands::{CommandSource, FUNCTION_LEVEL, Source};
use super::CommandFunction;
use super::scheduled::Scheduled;
use crate::log;

impl Game {
    pub(in crate::game) fn game_loop_source(&self) -> Source {
        let mut source = CommandSource::console(&self.shared.world);
        source.permission = FUNCTION_LEVEL;
        source.silent = true;
        Rc::new(source)
    }

    pub(in crate::game) fn compilation_source(&self) -> Source {
        Rc::new(CommandSource::compilation(self.shared.properties.function_permission_level, self.plugins.is_some()))
    }

    pub(in crate::game) fn tick_functions(&mut self) {
        if !self.shared.tick_rate.runs_normally() {
            return;
        }
        for function in self.functions.due() {
            let source = self.game_loop_source();
            self.execute_function(&function, source);
        }
    }

    pub(in crate::game) fn tick_scheduled(&mut self) {
        let now = self.shared.world.data.game_time;
        while let Some(callback) = self.scheduled.pop_due(now) {
            let functions: Vec<Rc<CommandFunction>> = match &callback {
                Scheduled::Function(id) => self.functions.library.function(id).cloned().into_iter().collect(),
                Scheduled::Tag(id) => self.functions.library.tag(id).to_vec(),
            };
            for function in functions {
                let source = self.game_loop_source();
                self.execute_function(&function, source);
            }
        }
    }

    pub(in crate::game) fn execute_function(&mut self, function: &CommandFunction, source: Source) {
        let Ok(instantiated) = function.instantiate(None) else {
            return;
        };
        if self.queue_in_context(Rc::clone(&instantiated), Rc::clone(&source)) {
            return;
        }
        let executed = self.execute_in_context(|execution| execution.queue_function(instantiated, source, Callback::empty()));
        if let Err(Escape(error)) = executed {
            let exception = error.into_fields().message.exception.map(|exception| format!("\n{}", exception.line())).unwrap_or_default();
            log::warn(&format!("Failed to execute function {}{exception}", function.id));
        }
        self.flush_all_signals();
    }
}
