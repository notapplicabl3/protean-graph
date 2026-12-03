//! The words of the documents of an aemorph: a row's facts and labels, the tooltip of the add
//! press with the lobby's limits, and the confirmation that names the document, says that each
//! chat loses it and that the file on the disk stays.

use super::*;

#[test]
fn a_row_says_its_kind_and_size_and_its_labels_name_the_document() {
    assert_eq!(facts(FileKind::Pdf, 482_133), "PDF · 482.1 KB");
    assert_eq!(facts(FileKind::Text, 2_210), "Text · 2.2 KB");
    assert_eq!(facts(FileKind::Other, 999), "File · 999 B");
    assert_eq!(
        row_label("Proposal.pdf", FileKind::Pdf, 482_133),
        "Proposal.pdf, PDF · 482.1 KB"
    );
    assert_eq!(adding_label("notes.md"), "Adding notes.md");
    assert_eq!(removing_label("notes.md"), "Removing notes.md");
    assert_eq!(remove_label("notes.md"), "Remove notes.md…");
    assert!(remove_help("notes.md").contains("It asks first."));
}

#[test]
fn the_add_tooltip_gives_the_lobbys_limits_and_none_before_them() {
    let limits = FileLimits {
        max_files: 20,
        max_bytes: 104_857_600,
        file_max_bytes: 25_165_824,
    };
    let help = add_help(Some(limits));
    assert!(help.starts_with("Add a file. Each chat of this aemorph can read it."));
    assert!(help.ends_with("Up to 20 documents · 25.2 MB each · 104.9 MB together"));
    // Other numbers from the lobby give other words: no number is a constant here.
    let small = FileLimits {
        max_files: 2,
        max_bytes: 15,
        file_max_bytes: 10,
    };
    assert!(add_help(Some(small)).ends_with("Up to 2 documents · 10 B each · 15 B together"));
    assert!(add_help(None).ends_with(NO_LIMITS));
}

#[test]
fn the_confirmation_names_the_document_the_chats_that_lose_it_and_the_disk() {
    assert_eq!(confirm_title("Proposal.pdf"), "Remove Proposal.pdf?");
    let message = confirm_message("Proposal.pdf", "Thesis notes");
    assert!(message.contains("Each chat of Thesis notes loses Proposal.pdf."));
    assert!(message.contains("you cannot undo this"));
    assert!(message.contains("The file on your disk stays."));
    assert_eq!(CONFIRM, "Remove");
}

#[test]
fn the_section_has_its_heading_press_and_quiet_line() {
    assert_eq!(SECTION, "Documents");
    assert_eq!(ADD, "Add document…");
    assert_eq!(
        EMPTY,
        "No documents. A document here is given to each chat of this aemorph."
    );
    assert_eq!(
        read_failed("timed out"),
        "The documents could not be read: timed out"
    );
    assert_eq!(
        read_again_failed("timed out"),
        "The documents could not be read again: timed out"
    );
}
