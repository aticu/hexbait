//! Implements a test that ensures that the built-in types build without error.

use hexbait_builtin_parsers::BUILTIN_WORLD;

/// Check that the built-ins work.
#[test]
fn builtins_work() {
    // ensure that the builtin world gets built
    std::hint::black_box(&*BUILTIN_WORLD);
}
