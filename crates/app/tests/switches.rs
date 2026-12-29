//! What Rune leaves out unless its switch is on in Cargo.toml, it refuses at run time with a
//! sentence. That sentence is only in the program when the switch is off.

#[test]
fn the_program_can_open_the_file_windows_of_the_system() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_bloodshed")).unwrap();
    let refusal = b"file dialogs need Rune's native-file-dialog feature";
    assert!(
        !program.windows(refusal.len()).any(|w| w == refusal),
        "turn on Rune's native-file-dialog feature: no file window opens without it"
    );
}
