//! The flavour of this build. Protean Prime is the version in use; Protean Dev is where a change
//! is tried first. One build-time value, `PROTEAN_FLAVOR`, selects the flavour, and four values
//! follow from it: the name, the bundle id, the settings folder and the default brain root.
//! `scripts/bundle.sh` holds the same name and bundle id for the bundle's `Info.plist`.

/// Which Protean this binary is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    /// The version in use. Only a promotion builds it.
    Prime,
    /// The version under change. A build with no `PROTEAN_FLAVOR` is Dev, and so is each test.
    Dev,
}

impl Flavour {
    /// The flavour that this binary was built as.
    pub fn built() -> Flavour {
        Self::named(option_env!("PROTEAN_FLAVOR"))
    }

    /// The flavour that a `PROTEAN_FLAVOR` value names: Prime for `prime`, Dev for all else.
    /// `scripts/bundle.sh` refuses a value that is not `prime` or `dev` before the build.
    pub fn named(value: Option<&str>) -> Flavour {
        match value {
            Some("prime") => Flavour::Prime,
            _ => Flavour::Dev,
        }
    }

    /// The app's name: the window, the menus, the About row and the notices.
    pub fn name(self) -> &'static str {
        match self {
            Flavour::Prime => "Protean Prime",
            Flavour::Dev => "Protean Dev",
        }
    }

    /// The bundle id. Prime keeps the app's first id, so its notice permission stays.
    pub fn bundle_id(self) -> &'static str {
        match self {
            Flavour::Prime => "com.protean.console.rune",
            Flavour::Dev => "com.protean.console.dev",
        }
    }

    /// The app's folder under `~/Library/Application Support`. Prime keeps the app's first
    /// folder, so its saved files stay.
    pub fn settings_folder(self) -> &'static str {
        match self {
            Flavour::Prime => "Protean Rune",
            Flavour::Dev => "Protean Dev",
        }
    }

    /// The default brain root, under the home folder.
    pub fn default_root(self) -> &'static str {
        match self {
            Flavour::Prime => "protean-prime/protean/brain/protean",
            Flavour::Dev => "protean/brain/protean",
        }
    }
}

#[cfg(test)]
#[path = "flavour_tests.rs"]
mod tests;
