//! `clipit-cli`: the command line as a console program of its own. A terminal
//! waits for it, which it does not do for the window program `ClipIt.exe`.

use clipit_cli::EXIT_FAILED;
use clipit_engine::{logging, Engine, Paths};

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let code = match Engine::open(Paths::detect()) {
        Ok(engine) => {
            let _log = logging::init(&engine.paths.logs(), false);
            clipit_cli::run(&arguments, &engine)
        }
        Err(error) => {
            eprintln!("error: {error}");
            EXIT_FAILED
        }
    };
    std::process::exit(code);
}
