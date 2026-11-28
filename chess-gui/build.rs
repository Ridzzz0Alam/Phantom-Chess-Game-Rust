//! Compiles the Slint UI into Rust code at build time.

fn main() -> Result<(), slint_build::CompileError> {
    slint_build::compile("ui/board.slint")
}
