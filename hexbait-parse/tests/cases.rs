//! Implements a test harness for the parser output.

use std::{ffi::OsStr, fs, io, path::Path};

use hexbait_common::{Input, RelativeOffset};
use hexbait_lang::{
    compile::{CompileResult, InputFile, StructId, World, compile_builtin_world, compile_files},
    eval::{View, eval_struct},
};
use hexbait_parse::result_to_json;

/// Goes through all test cases.
#[test]
fn cases() {
    insta::glob!("cases/**/spec.hbl", |spec_path| {
        let dir = spec_path.parent().unwrap();
        let spec = std::fs::read_to_string(spec_path).unwrap();

        let mut tests_run = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();

            if path.extension() != Some(OsStr::new("hex")) {
                continue;
            }

            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let hex_text = std::fs::read_to_string(&path).unwrap();
            let input =
                parse_hex(&hex_text).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            let debug_info = format!("\n=== Spec ===\n{spec}\n\n=== Hex ===\n{hex_text}");
            insta::assert_snapshot!(name.clone(), render(&input, spec_path), &debug_info);

            tests_run += 1;
        }

        if tests_run == 0 {
            panic!("no tests found in {}", dir.display());
        }
    });
}

/// Renders the parsed JSON for later diffing.
fn render(input: &[u8], path: &Path) -> String {
    let test_folder = path.parent().unwrap().to_path_buf();
    let mut builtin_folder = test_folder.clone();
    builtin_folder.push("builtin");

    let mut allow_warnings_path = test_folder.clone();
    allow_warnings_path.push("allow_warnings");
    let allow_warnings = allow_warnings_path.try_exists().unwrap();

    let builtin_files = read_all_hbl_files_in_dir(&builtin_folder);
    let builtin_world = unwrap_compile_result(
        compile_builtin_world(&Vec::from_iter(
            builtin_files
                .iter()
                .map(|(name, content)| InputFile::from_name_and_content(name, content)),
        )),
        path,
        allow_warnings,
    );

    let mut files = read_all_hbl_files_in_dir(&test_folder);
    let spec_file_idx = files
        .iter()
        .position(|(name, _)| name.ends_with("spec.hbl"))
        .unwrap();

    // ensure the spec file is the first
    let spec_file = files.remove(spec_file_idx);
    files.insert(0, spec_file);

    let world = unwrap_compile_result(
        compile_files(
            &Vec::from_iter(
                files
                    .iter()
                    .map(|(name, content)| InputFile::from_name_and_content(name, content)),
            ),
            Box::leak(Box::new(builtin_world)),
        ),
        path,
        allow_warnings,
    );

    let struct_id = StructId::main_struct_of_first_file();

    let view = View::from_input(Input::from_bytes(input));
    let result = eval_struct(&world, struct_id, view, RelativeOffset::ZERO);

    serde_json::to_string_pretty(&result_to_json(&result, true)).unwrap()
}

/// Parses a textual hex fixture into bytes.
///
/// The format is whitespace-separated runs of hex digits, each of which must
/// contain an even number of digits. `#` begins a comment that runs to the end
/// of the line.
fn parse_hex(source: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();

    for (line_idx, line) in source.lines().enumerate() {
        let line_no = line_idx + 1;
        let code = line.split_once('#').map_or(line, |(before, _)| before);

        for token in code.split_whitespace() {
            // `token` is a subslice of `line`, so the difference gives its column.
            let col = token.as_ptr() as usize - line.as_ptr() as usize + 1;

            if !token.len().is_multiple_of(2) {
                return Err(format!(
                    "{line_no}:{col}: `{token}` has {} hex digits, expected an even number",
                    token.len()
                ));
            }

            for (i, pair) in token.as_bytes().as_chunks::<2>().0.iter().enumerate() {
                let hi = nibble(pair[0]).ok_or_else(|| bad_digit(line_no, col + 2 * i, pair[0]))?;
                let lo =
                    nibble(pair[1]).ok_or_else(|| bad_digit(line_no, col + 2 * i + 1, pair[1]))?;
                bytes.push((hi << 4) | lo);
            }
        }
    }

    Ok(bytes)
}

/// Converts a single hex digit to its value.
fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Builds the error message for a byte that is not a hex digit.
fn bad_digit(line: usize, col: usize, byte: u8) -> String {
    format!("{line}:{col}: `{}` is not a hex digit", byte.escape_ascii())
}

/// Unwraps a compile result, panicking if it contains errors.
fn unwrap_compile_result(result: CompileResult<()>, path: &Path, allow_warnings: bool) -> World {
    match result {
        CompileResult::NoDiagnostics { ir: _, world } => world,
        CompileResult::WithWarnings {
            ir: _,
            world,
            diagnostics,
        } => {
            if allow_warnings {
                world
            } else {
                diagnostics.emit_to_stderr();
                panic!(
                    "test case {} had warnings, add an `allow_warnings` file next to `spec.hbl` to allow this",
                    path.display()
                );
            }
        }
        CompileResult::Failure { diagnostics } => {
            diagnostics.emit_to_stderr();
            panic!("test case {} did not compile correctly", path.display());
        }
    }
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
