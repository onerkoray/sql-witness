// Forward rustc's Windows GNU import library requests to the bundled LLVM tool.
fn main() -> std::io::Result<std::process::ExitCode> {
    let status = std::process::Command::new("zig")
        .arg("dlltool")
        .args(std::env::args_os().skip(1))
        .status()?;
    Ok(if status.success() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    })
}
