//! Implements a test harness for the hexbait-lang parser.

use std::path::Path;

use hexbait_lang::compile::{
    CompileResult, FileId, InputFile, ast::AstNode as _, compile_builtin_world, parser::parse_file,
};

/// Goes through all parser test cases and snapshots their parse trees.
#[test]
fn cases() {
    insta::glob!("parser-cases/**.hbl", |path| {
        snapshot_file_parse_tree(path);
    });
}

/// Goes through all built-in format definitions and snapshots their parse trees.
#[test]
fn format_definitions() {
    insta::glob!("../..", "format_descriptions/**.hbl", |path| {
        snapshot_file_parse_tree(path);
    });
}

/// Records a snapshot of the parse tree of the given file.
fn snapshot_file_parse_tree(path: &Path) {
    let name = path.file_name().unwrap().to_str().unwrap();
    let content = std::fs::read_to_string(path).unwrap();

    let parse = parse_file(&content, FileId::User(0));

    let mut result = format!("{:#?}\n--- diagnostics ---\n", parse.ast.syntax());

    // use the diagnostics of later stages too
    let diagnostics =
        match compile_builtin_world(&[InputFile::from_name_and_content(name, &content)]) {
            CompileResult::NoDiagnostics { ir: _, world: _ } => None,
            CompileResult::WithWarnings {
                ir: _,
                world: _,
                diagnostics,
            }
            | CompileResult::Failure { diagnostics } => Some(diagnostics),
        };

    if let Some(diagnostics) = diagnostics {
        for diagnostic in &diagnostics {
            result.push_str(&diagnostic.emit_to_str(&diagnostics).unwrap());
            result.push('\n');
        }
    } else {
        result.push_str("no diagnostics");
    }

    insta::assert_snapshot!(name, result, &content);

    assert_eq!(
        parse.ast.syntax().to_string(),
        content,
        "parsing should be lossless"
    );
}
