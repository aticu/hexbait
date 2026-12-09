//! Implements the console module.

use egui::{Key, Ui};
use hexbait_builtin_parsers::BUILTIN_WORLD;
use hexbait_common::{AbsoluteOffset, Input, Len};
use hexbait_lang::{
    compile::{CompileResult, compile_repl_statement},
    eval::{ValueKind, View, eval_repl_statement},
};

use crate::{
    gui::{diagnostic_emitter::emit_diagnostics, modules::parsed_value::show_value},
    state::{ConsoleEntry, State},
};

/// Shows a hexbait console in the GUI.
pub fn show(ui: &mut Ui, state: &mut State, input: &Input) {
    for i in 0..state.console.history().len() {
        let entry = &state.console.history()[i];

        ui.label(&entry.query);

        if let Some(diagnostics) = &entry.diagnostics {
            emit_diagnostics(ui, diagnostics);
        }

        if let Some(result) = &entry.result {
            show_value(
                ui,
                &state.settings,
                &mut state.scroll_state,
                &mut state.marked_locations,
                result,
            );

            if let ValueKind::Integer(int) = &result.value.kind
                && let Ok(int) = u64::try_from(int)
                && Len::from(int) < input.len()
                && ui.button("Jump to offset").clicked()
            {
                state
                    .scroll_state
                    .rearrange_bars_for_point(0, AbsoluteOffset::from(int));
            }
        }
    }

    if ui
        .text_edit_singleline(state.console.current_text())
        .lost_focus()
        && ui.input(|i| i.key_pressed(Key::Enter))
    {
        let query = state.console.current_text().to_string();
        state.console.current_text().clear();

        if !query.is_empty() {
            let (ir_and_world, diagnostics) = match compile_repl_statement(
                &query,
                &BUILTIN_WORLD,
                state.parse_state.user_world().cloned(),
            ) {
                CompileResult::NoDiagnostics { ir, world } => (Some((ir, world)), None),
                CompileResult::WithWarnings {
                    ir,
                    world,
                    diagnostics,
                } => (Some((ir, world)), Some(diagnostics)),
                CompileResult::Failure { diagnostics } => (None, Some(diagnostics)),
            };

            let result = if let Some((ir, world)) = &ir_and_world {
                let view = View::from_input(input.clone());

                Some(eval_repl_statement(world, ir, state.endianness, view))
            } else {
                None
            };

            state.console.add_history_entry(ConsoleEntry {
                query,
                diagnostics,
                result,
            });
        }
    }
}
