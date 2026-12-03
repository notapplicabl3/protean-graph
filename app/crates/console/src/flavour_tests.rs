use super::*;

#[test]
fn only_the_value_prime_names_prime() {
    assert_eq!(Flavour::named(Some("prime")), Flavour::Prime);
    for value in [None, Some("dev"), Some(""), Some("Prime"), Some("prime ")] {
        assert_eq!(Flavour::named(value), Flavour::Dev, "{value:?}");
    }
}

#[test]
fn prime_keeps_the_first_id_and_folder_and_reads_its_own_root() {
    let prime = Flavour::Prime;
    assert_eq!(prime.name(), "Protean Prime");
    assert_eq!(prime.bundle_id(), "com.protean.console.rune");
    assert_eq!(prime.settings_folder(), "Protean Rune");
    assert_eq!(prime.default_root(), "protean-prime/protean/brain/protean");
}

#[test]
fn dev_has_its_own_name_id_and_folder_and_reads_the_dev_root() {
    let dev = Flavour::Dev;
    assert_eq!(dev.name(), "Protean Dev");
    assert_eq!(dev.bundle_id(), "com.protean.console.dev");
    assert_eq!(dev.settings_folder(), "Protean Dev");
    assert_eq!(dev.default_root(), "protean/brain/protean");
}

#[test]
fn the_two_flavours_share_no_value() {
    let (prime, dev) = (Flavour::Prime, Flavour::Dev);
    assert_ne!(prime.name(), dev.name());
    assert_ne!(prime.bundle_id(), dev.bundle_id());
    assert_ne!(prime.settings_folder(), dev.settings_folder());
    assert_ne!(prime.default_root(), dev.default_root());
}

#[test]
fn a_test_build_is_dev() {
    assert_eq!(Flavour::built(), Flavour::Dev);
}
