//! A password typed at the terminal without showing it.
use std::io::{self, Write};

/// Shows `prompt` and reads one line of the terminal behind standard input, without its line end. What is typed is not shown, and
/// the terminal shows typing again afterwards, whatever went wrong. An error when standard input is not a terminal.
pub fn read_hidden(prompt: &str) -> io::Result<String> {
    let hidden = terminal::Hidden::start()?;
    eprint!("{prompt}");
    io::stderr().flush()?;
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line);
    drop(hidden);
    // The Enter was not shown either.
    eprintln!();
    read?;
    line.truncate(line.trim_end_matches(['\r', '\n']).len());
    Ok(line)
}

#[cfg(unix)]
mod terminal {
    use rustix::termios::{LocalModes, OptionalActions, Termios, tcgetattr, tcsetattr};
    use std::io;

    pub(super) struct Hidden(Termios);
    impl Hidden {
        pub(super) fn start() -> io::Result<Self> {
            let before = tcgetattr(io::stdin())?;
            let mut hidden = before.clone();
            hidden.local_modes.remove(LocalModes::ECHO | LocalModes::ECHONL);
            tcsetattr(io::stdin(), OptionalActions::Now, &hidden)?;
            Ok(Self(before))
        }
    }
    impl Drop for Hidden {
        fn drop(&mut self) { let _ = tcsetattr(io::stdin(), OptionalActions::Now, &self.0); }
    }
}

#[cfg(windows)]
mod terminal {
    use std::io;
    use windows_sys::Win32::{
        Foundation::HANDLE,
        System::Console::{ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode},
    };

    pub(super) struct Hidden(HANDLE, u32);
    impl Hidden {
        pub(super) fn start() -> io::Result<Self> {
            let mut before = 0;
            // SAFETY: the handle is this process's own standard input, which these calls refuse when it is not a console, and
            // `before` outlives the call that writes it.
            unsafe {
                let input = GetStdHandle(STD_INPUT_HANDLE);
                if GetConsoleMode(input, &raw mut before) == 0 { return Err(io::Error::last_os_error()); }
                if SetConsoleMode(input, (before & !ENABLE_ECHO_INPUT) | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT) == 0 { return Err(io::Error::last_os_error()); }
                Ok(Self(input, before))
            }
        }
    }
    impl Drop for Hidden {
        // SAFETY: the same handle as in `start`; standard input is not closed while this runs.
        fn drop(&mut self) { unsafe { SetConsoleMode(self.0, self.1); } }
    }
}
