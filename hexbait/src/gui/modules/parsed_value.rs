//! Implements showing of a parsed value.

use egui::{FontId, Layout, Response, RichText, ScrollArea, TextStyle, Ui, UiBuilder};
use hexbait_builtin_parsers::BUILTIN_WORLD;
use hexbait_common::{AbsoluteOffset, Input, Len, RelativeOffset};
use hexbait_lang::{
    compile::ir::{
        Symbol,
        path::{Path, PathComponent},
    },
    eval::{
        Diagnostic, DiagnosticId, DiagnosticLevel, ParseResult, StructContent, Value, ValueKind,
        View,
    },
};

use crate::{
    gui::diagnostic_emitter::emit_diagnostics,
    marking::MarkStore,
    state::{ParseType, ScrollState, Settings, State},
    window::Window,
};

/// Shows the parsed value module.
pub fn show(ui: &mut Ui, state: &mut State, input: &Input) {
    ui.horizontal(|ui| {
        ui.label("Parse as:");
        egui::ComboBox::new("parse_type", "")
            .selected_text(state.parse_state.parse_type.as_str())
            .show_ui(ui, |ui| {
                let arc_world = state.parse_state.user_world().cloned();
                let world = arc_world.as_deref().unwrap_or(&*BUILTIN_WORLD);
                ui.selectable_value(
                    &mut state.parse_state.parse_type,
                    ParseType::None,
                    ParseType::None.as_str(),
                );
                for description in world.struct_names() {
                    let value = ParseType::Builtin(description.into());
                    ui.selectable_value(
                        &mut state.parse_state.parse_type,
                        value.clone(),
                        value.as_str(),
                    );
                }
            });

        ui.label(RichText::new("⚠").color(ui.visuals().warn_fg_color))
            .on_hover_ui(|ui| {
                ui.label("Parsed value definitions are in beta and may not treat all cases correctly. Treat with care.");
            });
    });

    let response = ui.label(format!(
        "Parse offset: {} (0x{:x}, {})",
        state.parse_state.parse_offset.as_u64(),
        state.parse_state.parse_offset.as_u64(),
        state.parse_state.parse_offset.human(),
    ));

    if response.hovered() {
        state
            .marked_locations
            .mark_hovered_parsed_value(vec![Window::from_start_len(
                state.parse_state.parse_offset,
                Len::from(1),
            )]);
    }
    if response.clicked() {
        state
            .scroll_state
            .rearrange_bars_for_point(0, state.parse_state.parse_offset);
    }

    let world = state
        .parse_state
        .user_world()
        .map(|world| &**world)
        .unwrap_or(&*BUILTIN_WORLD);

    let view = View::from_input(input.clone());
    let view =
        view.subview(state.parse_state.parse_offset.to_relative()..view.len().as_relative_offset());
    let result = world
        .struct_with_name(&state.parse_state.parse_type.as_str())
        .map(|struct_id| {
            hexbait_lang::eval::eval_struct(world, struct_id, view, RelativeOffset::ZERO)
        });

    ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if let Some(diagnostics) = state.parse_state.user_diagnostics() {
                emit_diagnostics(ui, diagnostics);
            }
            if let Some(result) = result {
                show_value(
                    ui,
                    &state.settings,
                    &mut state.scroll_state,
                    &mut state.marked_locations,
                    &result,
                )
            }
        });
}

/// Information about what is hovered.
#[derive(Debug, PartialEq, Eq)]
pub enum HoverInfo {
    /// Nothing is hovered.
    Nothing,
    /// A value is hovered.
    Value {
        /// The path to the hovered value.
        path: Path,
    },
    /// An error is hovered.
    Error {
        /// The ID of the hovered error.
        id: DiagnosticId,
    },
}

/// Displays the given [`ParseResult`] in the GUI.
pub fn show_value(
    ui: &mut Ui,
    settings: &Settings,
    scroll_state: &mut ScrollState,
    marked_locations: &mut MarkStore,
    result: &ParseResult,
) {
    match show_value_raw(
        ui,
        settings,
        scroll_state,
        Path::new(),
        None,
        &result.value,
        &result.diagnostics,
    ) {
        HoverInfo::Nothing => (),
        HoverInfo::Value { path } => {
            if let Some(value) = result.value.subvalue_at_path(&path) {
                let mut locations = Vec::new();
                for range in value.provenance.byte_ranges() {
                    locations.push(Window::from(
                        AbsoluteOffset::from(*range.start())..=AbsoluteOffset::from(*range.end()),
                    ));
                }
                marked_locations.mark_hovered_parsed_value(locations);
            }
        }
        HoverInfo::Error { id } => {
            let mut locations = Vec::new();
            for range in result.diagnostics[id.raw_idx()].provenance.byte_ranges() {
                locations.push(Window::from(
                    AbsoluteOffset::from(*range.start())..=AbsoluteOffset::from(*range.end()),
                ));
            }
            marked_locations.mark_hovered_parse_err(locations);
        }
    }
}

/// Displays the given [`Value`] in the GUI.
///
/// The return value is the path of the hovered value.
pub fn show_value_raw(
    ui: &mut Ui,
    settings: &Settings,
    scroll_state: &mut ScrollState,
    path: Path,
    name: Option<&Symbol>,
    value: &Value,
    diagnostics: &[Diagnostic],
) -> HoverInfo {
    let name_prefix = if let Some(name) = name {
        format!("{name:?}: ")
    } else {
        String::new()
    };

    let mut this_hovered = false;
    let mut this_clicked = false;

    let mut handle_response = |response: Response| {
        if response.clicked() {
            this_clicked = true;
        } else if response.hovered() {
            this_hovered = true;
        }
    };

    let mut child_hovered = HoverInfo::Nothing;
    let mut hovered_diagnostic = None;

    match &value.kind {
        ValueKind::Error(err) => {
            hovered_diagnostic =
                hovered_diagnostic.or(render_diagnostic_and_return_hovered(ui, *err, diagnostics));
        }
        ValueKind::Boolean(_)
        | ValueKind::Integer(_)
        | ValueKind::Float(_)
        | ValueKind::EnumLit(_)
        | ValueKind::EnumValue { .. }
        | ValueKind::FlagsValue { .. } => {
            handle_response(ui.label(format!("{name_prefix}{:?},", value.kind)));
        }
        ValueKind::Bytes(bytes) => {
            ui.horizontal(|ui| {
                let old_spacing = ui.spacing_mut().item_spacing;
                ui.spacing_mut().item_spacing.x = 0.0;

                let font_size = TextStyle::Body.resolve(ui.style()).size;
                let hex_font = FontId::monospace(font_size);

                handle_response(ui.label(format!("{name_prefix}<")));
                let mut preview_buf = [0; _];
                match bytes.preview_slice(&mut preview_buf) {
                    Some(len) => {
                        let slice = &preview_buf[..len];

                        for (i, byte) in slice.iter().enumerate() {
                            handle_response(
                                ui.label(
                                    RichText::new(format!("{byte:02x}"))
                                        .font(hex_font.clone())
                                        .color(settings.byte_color(*byte)),
                                ),
                            );
                            if i != bytes.len() - 1 {
                                handle_response(
                                    ui.label(RichText::new(" ").font(hex_font.clone())),
                                );
                            }
                        }
                    }
                    None => {
                        let (prefix, suffix) = preview_buf.split_at(preview_buf.len() / 2);

                        for byte in prefix {
                            handle_response(
                                ui.label(
                                    RichText::new(format!("{byte:02x} "))
                                        .font(hex_font.clone())
                                        .color(settings.byte_color(*byte)),
                                ),
                            );
                        }

                        handle_response(ui.label("..."));

                        for byte in suffix {
                            handle_response(
                                ui.label(
                                    RichText::new(format!(" {byte:02x}"))
                                        .font(hex_font.clone())
                                        .color(settings.byte_color(*byte)),
                                ),
                            );
                        }
                    }
                }
                handle_response(ui.label(">,"));

                ui.spacing_mut().item_spacing = old_spacing;
            });
        }
        ValueKind::Struct { content } => {
            ui.vertical(|ui| {
                handle_response(ui.label(format!("{name_prefix}{{")));

                let mut child_rect = ui.cursor().intersect(ui.max_rect());
                child_rect.min.x += settings.font_size();
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(child_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        for content in content {
                            match content {
                                StructContent::Field { name, value } => {
                                    let mut path = path.clone();
                                    path.push(PathComponent::FieldAccess(name.clone()));

                                    let hovered = show_value_raw(
                                        ui,
                                        settings,
                                        scroll_state,
                                        path,
                                        Some(name),
                                        value,
                                        diagnostics,
                                    );
                                    if hovered != HoverInfo::Nothing {
                                        child_hovered = hovered;
                                    }
                                }
                                StructContent::Diagnostic(diagnostic_id) => {
                                    hovered_diagnostic = hovered_diagnostic.or(
                                        render_diagnostic_and_return_hovered(
                                            ui,
                                            *diagnostic_id,
                                            diagnostics,
                                        ),
                                    );
                                }
                            }
                        }
                    },
                );

                handle_response(ui.label("},"));
            });
        }
        ValueKind::Array { items, error } => {
            ui.vertical(|ui| {
                handle_response(ui.label(format!("{name_prefix}[")));

                let mut child_rect = ui.cursor().intersect(ui.max_rect());
                child_rect.min.x += settings.font_size();
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(child_rect)
                        .layout(Layout::top_down(egui::Align::Min)),
                    |ui| {
                        for (i, value) in items.iter().enumerate() {
                            let mut path = path.clone();
                            path.push(PathComponent::Indexing(i));

                            let hovered = show_value_raw(
                                ui,
                                settings,
                                scroll_state,
                                path,
                                None,
                                value,
                                diagnostics,
                            );
                            if hovered != HoverInfo::Nothing {
                                child_hovered = hovered;
                            }
                        }
                        if let Some(diagnostic) = error {
                            hovered_diagnostic = hovered_diagnostic.or(
                                render_diagnostic_and_return_hovered(ui, *diagnostic, diagnostics),
                            );
                        }
                    },
                );

                handle_response(ui.label("],"));
            });
        }
    }

    if this_clicked && let Some(byte_range) = value.provenance.byte_ranges().next() {
        scroll_state.rearrange_bars_for_point(0, AbsoluteOffset::from(*byte_range.start()));
    }

    if child_hovered != HoverInfo::Nothing {
        child_hovered
    } else if this_hovered {
        HoverInfo::Value { path: path.clone() }
    } else if let Some(err) = hovered_diagnostic {
        HoverInfo::Error { id: err }
    } else {
        HoverInfo::Nothing
    }
}

/// Renders the given error to the UI if it is present.
///
/// Returns the hovered error if it is hovered.
fn render_diagnostic_and_return_hovered(
    ui: &mut Ui,
    diagnostic_id: DiagnosticId,
    diagnostics: &[Diagnostic],
) -> Option<DiagnosticId> {
    let diagnostic = &diagnostics[diagnostic_id.raw_idx()];

    // TODO: use the error span to highlight it in a possible future editor

    let (ty_name, color) = match diagnostic.level {
        DiagnosticLevel::Fail => ("failure", ui.visuals().error_fg_color),
        DiagnosticLevel::Warn => ("warning", ui.visuals().warn_fg_color),
    };
    if ui
        .label(RichText::new(format!("parsing {ty_name}: {},", diagnostic.message)).color(color))
        .hovered()
    {
        Some(diagnostic_id)
    } else {
        None
    }
}
