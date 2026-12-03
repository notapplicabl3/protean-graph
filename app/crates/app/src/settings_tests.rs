use super::*;

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("protean-rune-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn brain_reads_the_path_after_the_flag() {
    assert_eq!(brain_arg(&words(&[])), Ok(None));
    assert_eq!(
        brain_arg(&words(&["--", "--brain", "/tmp/root"])),
        Ok(Some(PathBuf::from("/tmp/root")))
    );
    assert_eq!(
        brain_arg(&words(&["--brain=/tmp/r2"])),
        Ok(Some(PathBuf::from("/tmp/r2")))
    );
    assert!(brain_arg(&words(&["--brain"])).is_err());
    assert!(brain_arg(&words(&["--brain", "--other"])).is_err());
}

#[test]
fn the_saved_root_is_one_line_in_its_file() {
    let home = scratch("saved");
    let file = root_file_in(&home);
    assert!(file.ends_with("Library/Application Support/Protean Dev/brain-root"));
    assert_eq!(read_saved(&file), None);
    write_saved(&file, Path::new("/tmp/a root")).expect("write");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read"),
        "/tmp/a root\n"
    );
    assert_eq!(read_saved(&file), Some(PathBuf::from("/tmp/a root")));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn startup_takes_the_flag_for_one_launch_and_a_later_launch_reads_the_saved_root() {
    let home = scratch("startup");
    let file = root_file_in(&home);
    let first = startup(&words(&["--brain", "/tmp/brain-x"]), Some(&file)).expect("startup");
    assert_eq!(first.path(), Path::new("/tmp/brain-x"));
    assert!(!file.exists(), "the flag writes no saved root");
    let later = startup(&words(&[]), Some(&file)).expect("startup");
    assert!(
        later.is_default(),
        "a later plain launch is not sent to the flag's folder"
    );
    // A saved root: the flag wins for its own launch, the file keeps the saved root, and the
    // next plain launch reads it.
    write_saved(&file, Path::new("/tmp/brain-saved")).expect("write");
    let flagged = startup(&words(&["--brain", "/tmp/brain-x"]), Some(&file)).expect("startup");
    assert_eq!(flagged.path(), Path::new("/tmp/brain-x"));
    assert_eq!(read_saved(&file), Some(PathBuf::from("/tmp/brain-saved")));
    let plain = startup(&words(&[]), Some(&file)).expect("startup");
    assert_eq!(plain.path(), Path::new("/tmp/brain-saved"));
    assert!(!plain.is_default());
    let none = startup(&words(&[]), None).expect("startup");
    assert!(none.is_default(), "no flag and no file is the default root");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_name_the_master_switch_and_the_saved_root_are_read_from_the_apps_folder() {
    let folder = scratch("prefs");
    let empty = read_prefs(&folder);
    assert_eq!(empty.name, "", "no file keeps no name");
    assert_eq!(display_name(&empty.name), DEFAULT_NAME);
    assert_eq!(DEFAULT_NAME, "Operator");
    assert!(empty.notices.master, "the master is on without its file");
    assert_eq!(empty.root, None);
    write_name(&folder, "  A. Tester ").expect("write");
    write_master(&folder, false).expect("write");
    write_saved(&folder.join(ROOT_FILE), Path::new("/tmp/brain-chosen")).expect("write");
    let file = |name: &str| std::fs::read_to_string(folder.join(name)).expect("read");
    assert_eq!(file(NAME_FILE), "A. Tester\n");
    assert_eq!(file(MASTER_FILE), "off\n");
    assert_eq!(NAME_FILE, "operator-name");
    let back = read_prefs(&folder);
    assert_eq!(back.name, "A. Tester");
    assert_eq!(display_name(&back.name), "A. Tester");
    assert!(!back.notices.master);
    assert_eq!(back.root, Some(PathBuf::from("/tmp/brain-chosen")));
    write_master(&folder, true).expect("write");
    assert_eq!(file(MASTER_FILE), "on\n");
    assert!(read_prefs(&folder).notices.master);
    write_name(&folder, "   ").expect("write");
    assert_eq!(display_name(&read_prefs(&folder).name), DEFAULT_NAME);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_relative_root_is_made_absolute_and_a_tilde_stays() {
    assert!(absolute(Path::new("brain")).is_absolute());
    assert_eq!(
        absolute(Path::new("~/protean/b")),
        PathBuf::from("~/protean/b")
    );
}
