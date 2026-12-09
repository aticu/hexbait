//! Implements a test harness for the hexbait-lang static analysis.

use std::{ffi::OsStr, fs, io, path::Path};

use hexbait_lang::compile::{
    CompileResult, FileId, InputFile, ast::AstNode as _, compile_builtin_world, compile_files,
    parser::parse_file,
};

/// Goes through all analysis test cases and snapshots their parse trees.
#[test]
fn cases() {
    insta::glob!("analysis-cases/*.hbl", |path| {
        snapshot_file_diagnostics(path);
    });
}

/// Records a snapshot of the diagnostics for the given file.
fn snapshot_file_diagnostics(path: &Path) {
    let test_name = path.file_stem().unwrap().to_str().unwrap();
    let mut test_folder = path.parent().unwrap().to_path_buf();
    test_folder.push(test_name);
    let mut builtin_folder = test_folder.clone();
    builtin_folder.push("builtin");

    let builtin_files = read_all_hbl_files_in_dir(&builtin_folder);
    let builtin_world = Box::leak(Box::new(
        match compile_builtin_world(&Vec::from_iter(
            builtin_files
                .iter()
                .map(|(name, content)| InputFile::from_name_and_content(name, content)),
        )) {
            CompileResult::NoDiagnostics { ir: _, world } => world,
            CompileResult::WithWarnings {
                ir: _,
                world: _,
                diagnostics,
            }
            | CompileResult::Failure { diagnostics } => {
                diagnostics.emit_to_stderr();
                panic!("errors compiling the builtin world");
            }
        },
    ));

    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    let content = fs::read_to_string(path).unwrap();
    let mut files = read_all_hbl_files_in_dir(&test_folder);
    files.insert(0, (name.clone(), content.clone()));

    // use the diagnostics of later stages too
    let diagnostics = match compile_files(
        &Vec::from_iter(
            files
                .iter()
                .map(|(name, content)| InputFile::from_name_and_content(name, content)),
        ),
        builtin_world,
    ) {
        CompileResult::NoDiagnostics { ir: _, world: _ } => None,
        CompileResult::WithWarnings {
            ir: _,
            world: _,
            diagnostics,
        }
        | CompileResult::Failure { diagnostics } => Some(diagnostics),
    };

    let mut result = String::new();
    if let Some(diagnostics) = diagnostics {
        for diagnostic in &diagnostics {
            result.push_str(&diagnostic.emit_to_str(&diagnostics).unwrap());
            result.push('\n');
        }
    } else {
        result.push_str("no diagnostics");
    }

    insta::assert_snapshot!(name, result, &content);

    let parse = parse_file(&content, FileId::User(0));
    assert_eq!(
        parse.ast.syntax().to_string(),
        content,
        "parsing should be lossless"
    );
}

/// Reads all .hbl-files in a path and returns them in a deterministic order.
fn read_all_hbl_files_in_dir(path: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();

    let read_dir = match fs::read_dir(path) {
        Ok(read_dir) => read_dir,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return files,
        Err(err) => panic!("could not read test dir `{}`: {err}", path.display()),
    };

    for entry in read_dir {
        let entry = entry.unwrap();
        if entry.path().extension() == Some(OsStr::new("hbl")) {
            let name = entry
                .path()
                .strip_prefix(path.parent().unwrap())
                .unwrap()
                .as_os_str()
                .to_str()
                .unwrap()
                .to_string();
            let content = fs::read_to_string(entry.path()).unwrap();

            files.push((name, content));
        }
    }

    // ensure a deterministic order
    files.sort();

    files
}
