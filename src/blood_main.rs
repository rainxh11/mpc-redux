#![windows_subsystem = "windows"]

fn main() -> std::process::ExitCode {
    let mut args=std::env::args_os().skip(1);
    let command = args.next();
    if command.as_deref() == Some(std::ffi::OsStr::new("--blood-copy")) {
        let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
            eprintln!("Usage: MPC-REDUX-Blood --blood-copy <source> <new-file>");
            return std::process::ExitCode::from(2);
        };
        return match mpc_blood_ui::save_stream(input.as_ref(),output.as_ref()) {
            Ok(_) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Could not save stream: {error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if command.is_some_and(|arg|arg=="--blood-remux") {
        let (Some(input), Some(output), None)=(args.next(),args.next(),args.next()) else {
            eprintln!("Usage: MPC-REDUX-Blood --blood-remux <source> <output.mkv|output.dsm|output.wav>");
            return std::process::ExitCode::from(2);
        };
        return match mpc_blood_ui::remux_file(input.as_ref(),output.as_ref()) {
            Ok(())=>std::process::ExitCode::SUCCESS,
            Err(error)=>{
                eprintln!("Could not remux media: {error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if let Err(error) = mpc_blood_ui::initialize() {
        eprintln!("MPC-REDUX Blood startup failed: {error}");
        return std::process::ExitCode::FAILURE;
    }
    let status = match mpc_blood_ui::forward_launch() {
        Ok(false) => canopy::canopy_run(),
        Ok(true) => 0,
        Err(error) => {
            eprintln!("MPC-REDUX Blood launch failed: {error}");
            1
        }
    };
    mpc_blood_ui::shutdown();
    std::process::ExitCode::from(status as u8)
}
